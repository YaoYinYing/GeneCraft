# Reagent catalog sources

This document is generated from the bundled catalog registry (`genecraft --reagent-sources`). Do not edit it by hand: change the package under `assets/reagents/<provider-id>/package.json` and regenerate.

Every shipped product record cites one source id below. The detail view in **Tools → Reagent Library** shows the same source id and link. Each package is data only: catalog numbers, product names, package sizes and reported values are compiled from the cited official product pages; descriptions are original GeneCraft wording. Values a page does not state are listed as *missing information* on the product and are never estimated. The packages contain factual identifiers and links only — no vendor text, images, logos or calculator code are redistributed.

Legend: *Revision* is the document revision when the page states one (— otherwise); the retrieval date applies to every source of a package. *Fields supported* is the field-level locator recorded in the package (where in the page the record's fields come from).

## Summary

| Provider id | Manufacturer | Coverage group | Products | Sources | Records with missing information |
|---|---|---|---:|---:|---:|
| `bio-rad` | Bio-Rad | North America | 12 | 6 | 10 |
| `bioneer` | Bioneer | Asia-Pacific | 12 | 12 | 12 |
| `eurx` | EURx | Europe | 10 | 10 | 10 |
| `idt` | Integrated DNA Technologies (IDT) | North America | 8 | 3 | 7 |
| `jena-bioscience` | Jena Bioscience | Europe | 6 | 6 | 3 |
| `merck` | Merck / Sigma-Aldrich | Europe | 7 | 7 | 4 |
| `neb` | New England Biolabs (NEB) | North America | 18 | 18 | 13 |
| `promega` | Promega | North America | 10 | 10 | 10 |
| `qiagen` | QIAGEN | Europe | 9 | 9 | 9 |
| `roche` | Roche Life Science | Europe | 6 | 6 | 6 |
| `solis` | Solis BioDyne | Europe | 13 | 13 | 10 |
| `takara` | Takara Bio | Asia-Pacific | 17 | 15 | 13 |
| `thermo-fisher` | Thermo Fisher Scientific | North America | 19 | 19 | 17 |
| `toyo` | TOYOBO | Asia-Pacific | 12 | 11 | 12 |
| `transgen` | TransGen Biotech | Asia-Pacific | 9 | 9 | 9 |
| `vazyme` | Vazyme Biotech | Asia-Pacific | 21 | 14 | 21 |
| `yeasen` | Yeasen Biotechnology | Asia-Pacific | 8 | 8 | 8 |
| `zymo` | Zymo Research | North America | 6 | 6 | 6 |

## Normalization and limitations

- Manufacturer names, storefronts and sub-brands are normalized into one provider per manufacturer; the brand of each product (for example Invitrogen or Applied Biosystems within Thermo Fisher Scientific) is kept on the record.
- Product identifiers are namespaced as `<provider-id>:<slug>` and are independent of translated names, list order and vendor SKUs; the vendor catalog numbers stay in `sku` and `variants`. They are not connected to the restriction-enzyme recognition database.
- Reported values keep their units and basis (for example concentration of a stock vs. a final concentration in the reaction). A value the source does not disclose is listed under missing information; it is never filled with zero or a guess.
- Storefronts: NEB was read on the official China catalog (neb.cn), Bio-Rad on the zh-cn ordering pages of bio-rad.com, Merck / Sigma-Aldrich on sigmaaldrich.cn, Yeasen on yeasen.com and Vazyme and TransGen on their global English sites; the catalog numbers are the manufacturers' own.
- Prices, stock, promotions, local currency and lot data are not included.

## Bio-Rad (`bio-rad`)

- Homepage: <https://www.bio-rad.com/>
- Coverage group: North America
- Also searched as: Bio-Rad Laboratories, BioRad, Biorad, bio-rad.com
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 12 · Source documents: 6
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Curated from the Hong Kong / China ordering pages of bio-rad.com (bio-rad.com/zh-cn), which list the same catalog numbers as the US storefront; ordering tables are shown there in the page text. Local list prices are not included.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `b1` | Standard PCR Enzymes and Reagents (iTaq DNA Polymerase, dNTP Solution Mix, MgCl2 Solution) | <https://www.bio-rad.com/zh-cn/product/standard-pcr-enzymes-reagents?ID=NVEO294VY> | 2026-12-28 | — | Product page: Ordering (订购) table (catalog number, pack description) and Specifications | `bio-rad:itaq-dna-polymerase`, `bio-rad:dntp-solution-mix`, `bio-rad:mgcl2-solution-for-pcr` |
| `b2` | High-Fidelity PCR Kits (iProof) | <https://www.bio-rad.com/zh-cn/product/high-fidelity-pcr-kits?ID=NVEO59KG4> | 2026-12-28 | — | Product page: Ordering (订购) table (catalog number, pack description) and Specifications | `bio-rad:iproof-high-fidelity-dna-polymerase`, `bio-rad:iproof-hf-master-mix`, `bio-rad:iproof-gc-master-mix`, `bio-rad:iproof-high-fidelity-pcr-kit` |
| `b3` | SsoAdvanced Universal SYBR Green Supermix | <https://www.bio-rad.com/zh-cn/product/ssoadvanced-universal-sybr-green-supermix?ID=MH5H1EE8Z> | 2026-12-28 | — | Product page: Ordering (订购) table (catalog number, pack description) and Specifications | `bio-rad:ssoadvanced-universal-sybr-green-supermix` |
| `b4` | iTaq Universal One-Step RT-qPCR Kit | <https://www.bio-rad.com/zh-cn/product/itaq-universal-one-step-rt-qpcr-kit?ID=NVENWV15> | 2026-12-28 | — | Product page: Ordering (订购) table (catalog number, pack description) and Specifications | `bio-rad:itaq-universal-sybr-green-one-step-kit`, `bio-rad:itaq-universal-probes-one-step-kit` |
| `b5` | iScript Advanced cDNA Synthesis Kit for RT-qPCR | <https://www.bio-rad.com/zh-cn/product/iscript-advanced-cdna-synthesis-kit-for-rt-qpcr> | 2026-12-28 | — | Product page: Ordering (订购) table (catalog number, pack description) and Specifications | `bio-rad:iscript-advanced-cdna-synthesis-kit` |
| `b6` | iScript Reverse Transcription Supermix for RT-qPCR | <https://www.bio-rad.com/zh-cn/product/iscript-reverse-transcription-supermix-for-rt-qpcr> | 2026-12-28 | — | Product page: Ordering (订购) table (catalog number, pack description) and Specifications | `bio-rad:iscript-reverse-transcription-supermix` |

## Bioneer (`bioneer`)

- Homepage: <https://eng.bioneer.com/>
- Coverage group: Asia-Pacific
- Also searched as: Bioneer, Bioneer Corporation, AccuPower, eng.bioneer.com, bioneer.com
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 12 · Source documents: 12
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Curated from the English product pages of eng.bioneer.com. Catalog numbers, tube/plate formats, reaction volumes and component options come from the ordering table of each page; product descriptions come from the Product Overview. USD prices are not included.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `d1` | AccuPower PCR PreMix & Master Mix | <https://eng.bioneer.com/20-k-2012-cfg.html> | 2026-12-28 | — | Product page: Ordering table (Cat. No., option, size) and Product Overview / Features | `bioneer:accupower-pcr-premix-master-mix` |
| `d2` | AccuPower PCR PreMix (with UDG) | <https://eng.bioneer.com/20-k-2012-1-cfg.html> | 2026-12-28 | — | Product page: Ordering table (Cat. No., option, size) and Product Overview / Features | `bioneer:accupower-pcr-premix-with-udg` |
| `d3` | AccuPower Taq PCR PreMix & Master Mix | <https://eng.bioneer.com/20-k-2601-cfg.html> | 2026-12-28 | — | Product page: Ordering table (Cat. No., option, size) and Product Overview / Features | `bioneer:accupower-taq-pcr-premix-master-mix` |
| `d4` | AccuPower HotStart PCR PreMix | <https://eng.bioneer.com/20-k-5050-cfg.html> | 2026-12-28 | — | Product page: Ordering table (Cat. No., option, size) and Product Overview / Features | `bioneer:accupower-hotstart-pcr-premix` |
| `d5` | AccuPower HotStart Pfu PCR PreMix | <https://eng.bioneer.com/20-k-2301-cfg.html> | 2026-12-28 | — | Product page: Ordering table (Cat. No., option, size) and Product Overview / Features | `bioneer:accupower-hotstart-pfu-pcr-premix` |
| `d6` | AccuPower Pfu PCR PreMix & Master Mix | <https://eng.bioneer.com/20-k-2022-cfg.html> | 2026-12-28 | — | Product page: Ordering table (Cat. No., option, size) and Product Overview / Features | `bioneer:accupower-pfu-pcr-premix-master-mix` |
| `d7` | AccuPower RT PreMix & Master Mix | <https://eng.bioneer.com/20-k-2041-cfg.html> | 2026-12-28 | — | Product page: Ordering table (Cat. No., option, size) and Product Overview / Features | `bioneer:accupower-rt-premix-master-mix` |
| `d8` | AccuPower RT-PCR PreMix & Master Mix | <https://eng.bioneer.com/20-k-2055-cfg.html> | 2026-12-28 | — | Product page: Ordering table (Cat. No., option, size) and Product Overview / Features | `bioneer:accupower-rt-pcr-premix-master-mix` |
| `d9` | AccuPower DualStar qPCR PreMix | <https://eng.bioneer.com/20-k-6100-cfg.html> | 2026-12-28 | — | Product page: Ordering table (Cat. No., option, size) and Product Overview / Features | `bioneer:accupower-dualstar-qpcr-premix` |
| `d10` | MagListo 5M Plasmid Extraction Kit | <https://eng.bioneer.com/20-k-3601-cfg.html> | 2026-12-28 | — | Product page: Ordering table (Cat. No., option, size) and Product Overview / Features | `bioneer:maglisto-5m-plasmid-extraction-kit` |
| `d11` | Top DNA Polymerase | <https://eng.bioneer.com/20-e-3100-cfg.html> | 2026-12-28 | — | Product page: Ordering table (Cat. No., option, size) and Product Overview / Features | `bioneer:top-dna-polymerase` |
| `d12` | Taq DNA Polymerase | <https://eng.bioneer.com/20-e-2011-cfg.html> | 2026-12-28 | — | Product page: Ordering table (Cat. No., option, size) and Product Overview / Features | `bioneer:taq-dna-polymerase` |

## EURx (`eurx`)

- Homepage: <https://eurx.com.pl/>
- Coverage group: Europe
- Also searched as: EURx, EURx Sp. z o.o., EURx Ltd., eurx.com.pl
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 10 · Source documents: 10
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Catalog numbers, sizes and descriptions come from the English product pages of eurx.com.pl; the PRICES table supplies the catalog-number suffix (-01, -02, ...) for each size. EUR prices are not included. EURx also sells the same enzymes in kits (EK... catalog numbers) and 'Color' variants; those are not listed here.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `e1` | Taq DNA Polymerase (E2500) | <https://eurx.com.pl/product/e2500/> | 2026-12-28 | — | Product page: product description and PRICES table (catalog number, size) | `eurx:taq-dna-polymerase` |
| `e2` | OptiTaq DNA Polymerase (E2600) | <https://eurx.com.pl/product/e2600/> | 2026-12-28 | — | Product page: product description and PRICES table (catalog number, size) | `eurx:optitaq-dna-polymerase` |
| `e3` | Pfu DNA Polymerase (E1114) | <https://eurx.com.pl/product/e1114/> | 2026-12-28 | — | Product page: product description and PRICES table (catalog number, size) | `eurx:pfu-dna-polymerase` |
| `e4` | Color OptiTaq PCR Master Mix (2x) (E2915) | <https://eurx.com.pl/product/e2915/> | 2026-12-28 | — | Product page: product description and PRICES table (catalog number, size) | `eurx:color-optitaq-pcr-master-mix-2x` |
| `e5` | onTaq PCR Master Mix (2x) (E2714) | <https://eurx.com.pl/product/e2714/> | 2026-12-28 | — | Product page: product description and PRICES table (catalog number, size) | `eurx:ontaq-pcr-master-mix-2x` |
| `e6` | SpeedyLink DNA Ligation Kit (E1055) | <https://eurx.com.pl/product/e1055/> | 2026-12-28 | — | Product page: product description and PRICES table (catalog number, size) | `eurx:speedy-link-dna-ligation-kit` |
| `e7` | T4 DNA Ligase (E1060) | <https://eurx.com.pl/product/e1060/> | 2026-12-28 | — | Product page: product description and PRICES table (catalog number, size) | `eurx:t4-dna-ligase` |
| `e8` | Perfect 1 kb DNA Ladder (E3130) | <https://eurx.com.pl/product/e3130/> | 2026-12-28 | — | Product page: product description and PRICES table (catalog number, size) | `eurx:perfect-1kb-dna-ladder` |
| `e9` | Direct Tissue PCR Kit (E0940) | <https://eurx.com.pl/product/e0940/> | 2026-12-28 | — | Product page: product description and PRICES table (catalog number, size) | `eurx:direct-tissue-pcr-kit` |
| `e10` | 50 x TAE (Molecular Biology Grade) (E0220) | <https://eurx.com.pl/product/e0220/> | 2026-12-28 | — | Product page: product description and PRICES table (catalog number, size) | `eurx:50x-tae-buffer` |

## Integrated DNA Technologies (IDT) (`idt`)

- Homepage: <https://www.idtdna.com/>
- Coverage group: North America
- Also searched as: IDT, Integrated DNA Technologies, idtdna, idtdna.com
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 8 · Source documents: 3
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Catalog numbers, unit sizes and reactions per order come from the Ordering tables of the cited pages. IDT's custom oligos and predesigned assays are not part of this catalog; only catalog reagents with fixed catalog numbers are listed.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `i1` | PrimeTime Gene Expression Master Mix | <https://www.idtdna.com/pages/products/qpcr-and-pcr/gene-expression/primetime-gene-expression-master-mix> | 2026-12-28 | — | Product page: Ordering table (Quantity / Product / Catalog #) and Product details | `idt:primetime-gene-expression-master-mix` |
| `i2` | RNase H2 Enzyme | <https://www.idtdna.com/pages/products/qpcr-and-pcr/master-mixes-reagents/rnase-h-enzyme> | 2026-12-28 | — | Product page: Ordering table (Quantity / Product / Catalog #) and Product details | `idt:rnase-h2-enzyme-kit`, `idt:rnase-h2-enzyme-large`, `idt:rnase-h2-enzyme-dilution-buffer` |
| `i3` | Buffers and solutions (Nuclease Free Water, Nuclease-Free Duplex Buffer, IDTE) | <https://www.idtdna.com/pages/products/reagents-and-kits/buffers-and-solutions> | 2026-12-28 | — | Product page: Ordering table (Quantity / Product / Catalog #) and Product details | `idt:nuclease-free-water`, `idt:nuclease-free-duplex-buffer`, `idt:idte-ph-7-5`, `idt:idte-ph-8-0` |

## Jena Bioscience (`jena-bioscience`)

- Homepage: <https://www.jenabioscience.com/>
- Coverage group: Europe
- Also searched as: Jena Bioscience, Jena, jenabioscience.com, PCR-211, PCR Classics
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 6 · Source documents: 6
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: The PCR Classics products are shown on the English product pages of jenabioscience.com. Catalog codes carry a size suffix (PCR-166S/L/XL, PCR-211S/L/XL, M-217S). Prices in EUR are not included.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `j1` | Taq Polymerase Kit (PCR-211) | <https://www.jenabioscience.com/molecular-biology/pcr-classics/polymerases-core-kits/pcr-211-taq-polymerase-kit> | 2026-12-28 | — | Product page: product information (Amount, Concentration, Content) and Description | `jena-bioscience:taq-polymerase-kit` |
| `j2` | Taq Polymerase / Labeling Buffer (PCR-201) | <https://www.jenabioscience.com/molecular-biology/pcr-classics/polymerases-core-kits/pcr-201-taq-polymerase-labeling-buffer> | 2026-12-28 | — | Product page: product information (Amount, Concentration, Content) and Description | `jena-bioscience:taq-polymerase-labeling-buffer` |
| `j3` | High Fidelity Polymerase (PCR-204) | <https://www.jenabioscience.com/molecular-biology/pcr-classics/polymerases-core-kits/pcr-204-high-fidelity-polymerase> | 2026-12-28 | — | Product page: product information (Amount, Concentration, Content) and Description | `jena-bioscience:high-fidelity-polymerase` |
| `j4` | Pfu-X Polymerase (PCR-207) | <https://www.jenabioscience.com/molecular-biology/pcr-classics/polymerases-core-kits/pcr-207-pfu-x-polymerase> | 2026-12-28 | — | Product page: product information (Amount, Concentration, Content) and Description | `jena-bioscience:pfu-x-polymerase` |
| `j5` | Crystal Taq Master (2x) (PCR-166) | <https://www.jenabioscience.com/molecular-biology/pcr-classics/master-mixes/pcr-166-crystal-taq-master-2x> | 2026-12-28 | — | Product page: product information (Amount, Concentration, Content) and Description | `jena-bioscience:crystal-taq-master-2x` |
| `j6` | 1 kb DNA Ladder (M-217) | <https://www.jenabioscience.com/molecular-biology/pcr-classics/dna-ladders/log-scale-dna-ladders/m-217-1-kb-dna-ladder> | 2026-12-28 | — | Product page: product information (Amount, Concentration, Content) and Description | `jena-bioscience:1kb-dna-ladder` |

## Merck / Sigma-Aldrich (`merck`)

- Homepage: <https://www.sigmaaldrich.com/>
- Coverage group: Europe
- Also searched as: Merck, MilliporeSigma, Sigma, Sigma-Aldrich, Merck KGaA, sigmaaldrich.cn
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 7 · Source documents: 7
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Product pages were read on the official Sigma-Aldrich China storefront (sigmaaldrich.cn), because the US storefront refused automated page access during curation; catalog numbers and pack-form suffixes are the same as on sigmaaldrich.com. Local CNY list prices are not included. Molecular-biology reagents only; general chemicals, antibodies and kits from other brands are out of scope.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `m1` | Taq DNA Polymerase with 10× PCR reaction buffer containing MgCl2 (D1806) | <https://www.sigmaaldrich.cn/CN/zh/product/sigma/d1806> | 2026-12-28 | — | Product page: specification selector (catalog number and pack size) and Properties table (属性) | `merck:taq-dna-polymerase-with-mgcl2-buffer` |
| `m2` | Taq DNA Polymerase with 10× PCR reaction buffer without MgCl2 (D4545) | <https://www.sigmaaldrich.cn/CN/zh/product/sigma/d4545> | 2026-12-28 | — | Product page: specification selector (catalog number and pack size) and Properties table (属性) | `merck:taq-dna-polymerase-without-mgcl2-buffer` |
| `m3` | DNA Ligase from T4-infected Escherichia coli (D2886) | <https://www.sigmaaldrich.cn/CN/zh/product/sigma/d2886> | 2026-12-28 | — | Product page: specification selector (catalog number and pack size) and Properties table (属性) | `merck:t4-dna-ligase` |
| `m4` | Deoxynucleotide Mix, 10 mM (D7295) | <https://www.sigmaaldrich.cn/CN/zh/product/sigma/d7295> | 2026-12-28 | — | Product page: specification selector (catalog number and pack size) and Properties table (属性) | `merck:deoxynucleotide-mix-10mm` |
| `m5` | Agarose, BioReagent, for molecular biology, low EEO (A9539) | <https://www.sigmaaldrich.cn/CN/zh/product/sigma/a9539> | 2026-12-28 | — | Product page: specification selector (catalog number and pack size) and Properties table (属性) | `merck:agarose-low-eeo` |
| `m6` | 1 kb DNA Ladder (D0428) | <https://www.sigmaaldrich.cn/CN/zh/product/sigma/d0428> | 2026-12-28 | — | Product page: specification selector (catalog number and pack size) and Properties table (属性) | `merck:1kb-dna-ladder` |
| `m7` | Tris-acetate-EDTA buffer, 10× concentrate, powder blend (T4038) | <https://www.sigmaaldrich.cn/CN/zh/product/sigma/t4038> | 2026-12-28 | — | Product page: specification selector (catalog number and pack size) and Properties table (属性) | `merck:tae-buffer-10x` |

## New England Biolabs (NEB) (`neb`)

- Homepage: <https://www.neb.com/>
- Coverage group: North America
- Also searched as: NEB, New England Biolabs, NEB中国, neb.cn
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 18 · Source documents: 18
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Curated from the official NEB China catalog (neb.cn), which lists the same catalog numbers and English product names as neb.com. Local prices and stock by city are not included. The catalog number table and the kit component table (组分) of each cited page are the evidence for every field.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `s1` | Q5 High-Fidelity DNA Polymerase | <https://www.neb.cn/zh-cn/products/m0491-q5-high-fidelity-dna-polymerase> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:q5-high-fidelity-dna-polymerase` |
| `s2` | Q5 High-Fidelity 2X Master Mix | <https://www.neb.cn/zh-cn/products/m0492-q5-high-fidelity-2x-master-mix> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:q5-high-fidelity-2x-master-mix` |
| `s3` | Taq DNA Polymerase with Standard Taq Buffer | <https://www.neb.cn/zh-cn/products/m0273-taq-dna-polymerase-with-standard-taq-buffer> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:taq-dna-polymerase-with-standard-taq-buffer` |
| `s4` | Phusion High-Fidelity DNA Polymerase | <https://www.neb.cn/zh-cn/products/m0530-phusion-high-fidelity-dna-polymerase> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:phusion-high-fidelity-dna-polymerase` |
| `s5` | T4 DNA Ligase | <https://www.neb.cn/zh-cn/products/m0202-t4-dna-ligase> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:t4-dna-ligase` |
| `s6` | EcoRI-HF | <https://www.neb.cn/zh-cn/products/r3101-ecori-hf> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:ecori-hf` |
| `s7` | HindIII-HF | <https://www.neb.cn/zh-cn/products/r3104-hindiii-hf> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:hindiii-hf` |
| `s8` | rCutSmart Buffer | <https://www.neb.cn/zh-cn/products/b6004-rcutsmart-buffer> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:rcutsmart-buffer` |
| `s9` | Deoxynucleotide (dNTP) Solution Mix | <https://www.neb.cn/zh-cn/products/n0447-deoxynucleotide-dntp-solution-mix> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:dntp-solution-mix` |
| `s10` | Luna Universal qPCR Master Mix | <https://www.neb.cn/zh-cn/products/m3003-luna-universal-qpcr-master-mix> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:luna-universal-qpcr-master-mix` |
| `s11` | ProtoScript II Reverse Transcriptase | <https://www.neb.cn/zh-cn/products/m0368-protoscript-ii-reverse-transcriptase> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:protoscript-ii-reverse-transcriptase` |
| `s12` | ProtoScript First Strand cDNA Synthesis Kit | <https://www.neb.cn/zh-cn/products/e6300-protoscript-first-strand-cdna-synthesis-kit> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:protoscript-first-strand-cdna-synthesis-kit` |
| `s13` | Q5 High-Fidelity PCR Kit | <https://www.neb.cn/zh-cn/products/e0555-q5-highfidelity-pcr-kit> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:q5-high-fidelity-pcr-kit` |
| `s14` | Gibson Assembly Master Mix | <https://www.neb.cn/zh-cn/products/e2611-gibson-assembly-master-mix> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:gibson-assembly-master-mix` |
| `s15` | Phusion High-Fidelity PCR Master Mix with HF Buffer | <https://www.neb.cn/zh-cn/products/m0531-phusion-high-fidelity-pcr-master-mix-with-hf-buffer> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:phusion-high-fidelity-pcr-master-mix-with-hf-buffer` |
| `s16` | T4 DNA Ligase Reaction Buffer | <https://www.neb.cn/zh-cn/products/b0202-t4-dna-ligase-reaction-buffer> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:t4-dna-ligase-reaction-buffer` |
| `s17` | Taq 2X Master Mix | <https://www.neb.cn/zh-cn/products/m0270-taq-2x-master-mix> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:taq-2x-master-mix` |
| `s18` | Luna SARS-CoV-2 RT-qPCR Multiplex Assay Kit | <https://www.neb.cn/zh-cn/products/e3019-luna-sars-cov-2-rt-qpcr-multiplex-assay-kit> | 2026-12-28 | — | Product page: catalog number table (catalog no., concentration, size), product component table and product information | `neb:luna-sars-cov-2-rt-qpcr-multiplex-assay-kit` |

## Promega (`promega`)

- Homepage: <https://www.promega.com/>
- Coverage group: North America
- Also searched as: Promega Corporation, Promega Corp, GoTaq, promega.com
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 10 · Source documents: 10
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Catalog numbers and size options come from the catalog block of the cited US product pages; the other package sizes are selectable options on the same page. Prices and promotions are not included. No predicted or performance values are inferred from vendor marketing text.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `p1` | GoTaq G2 DNA Polymerase | <https://www.promega.com/products/pcr/taq-polymerase/gotaq-g2-dna-polymerase/> | 2026-12-28 | — | Product page: catalog number block (catalog number, size options), Overview text and Specifications | `promega:gotaq-g2-dna-polymerase` |
| `p2` | GoTaq G2 Hot Start Master Mixes | <https://www.promega.com/products/pcr/taq-polymerase/gotaq-g2-hot-start-master-mixes/> | 2026-12-28 | — | Product page: catalog number block (catalog number, size options), Overview text and Specifications | `promega:gotaq-g2-hot-start-master-mixes` |
| `p3` | GoTaq Flexi DNA Polymerase | <https://www.promega.com/products/pcr/taq-polymerase/gotaq-flexi-dna-polymerase/> | 2026-12-28 | — | Product page: catalog number block (catalog number, size options), Overview text and Specifications | `promega:gotaq-flexi-dna-polymerase` |
| `p4` | GoTaq Flexi Reaction Buffers | <https://www.promega.com/products/pcr/taq-polymerase/gotaq-flexi-reaction-buffers/> | 2026-12-28 | — | Product page: catalog number block (catalog number, size options), Overview text and Specifications | `promega:gotaq-flexi-reaction-buffers` |
| `p5` | Pfu DNA Polymerase | <https://www.promega.com/products/pcr/taq-polymerase/pfu-dna-polymerase/> | 2026-12-28 | — | Product page: catalog number block (catalog number, size options), Overview text and Specifications | `promega:pfu-dna-polymerase` |
| `p6` | dNTP Mix | <https://www.promega.com/products/pcr/taq-polymerase/dntp-mix/> | 2026-12-28 | — | Product page: catalog number block (catalog number, size options), Overview text and Specifications | `promega:dntp-mix` |
| `p7` | pGEM-T Easy Vector Systems | <https://www.promega.com/products/pcr/pcr-cloning/pgem-t-easy-vector-systems/> | 2026-12-28 | — | Product page: catalog number block (catalog number, size options), Overview text and Specifications | `promega:pgem-t-easy-vector-systems` |
| `p8` | GoScript Reverse Transcriptase | <https://www.promega.com/products/pcr/rt-pcr/goscript-reverse-transcriptase/> | 2026-12-28 | — | Product page: catalog number block (catalog number, size options), Overview text and Specifications | `promega:goscript-reverse-transcriptase` |
| `p9` | GoTaq Endure qPCR Master Mix and RT-qPCR System | <https://www.promega.com/products/pcr/qpcr-and-rt-qpcr/gotaq-endure-qpcr-master-mix-and-rt-qpcr-system/> | 2026-12-28 | — | Product page: catalog number block (catalog number, size options), Overview text and Specifications | `promega:gotaq-endure-qpcr-master-mix` |
| `p10` | GoTaq G2 Master Mixes | <https://www.promega.com/products/pcr/taq-polymerase/pcr-master-mix/> | 2026-12-28 | — | Product page: catalog number block (catalog number, size options), Overview text and Specifications | `promega:gotaq-g2-master-mixes` |

## QIAGEN (`qiagen`)

- Homepage: <https://www.qiagen.com/>
- Coverage group: Europe
- Also searched as: Qiagen, QIAGEN GmbH, QIAquick, QIAprep, RNeasy, qiagen.com
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 9 · Source documents: 9
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Catalog numbers, pack contents and sizes come from the product title / Cat. no. block of each cited US product page. Local prices and promotions are not included. The QIAGEN pages were read through a browser session (the site returns HTTP 403 to simple downloads).
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `q1` | QIAquick PCR Purification Kit | <https://www.qiagen.com/us/products/discovery-and-translational-research/dna-rna-purification/dna-purification/dna-clean-up/qiaquick-pcr-purification-kit> | 2026-12-28 | — | Product page: product title with Cat no. / ID and pack contents, Product Details text | `qiagen:qiaquick-pcr-purification-kit` |
| `q2` | QIAquick Gel Extraction Kit | <https://www.qiagen.com/us/products/discovery-and-translational-research/dna-rna-purification/dna-purification/dna-clean-up/qiaquick-gel-extraction-kit> | 2026-12-28 | — | Product page: product title with Cat no. / ID and pack contents, Product Details text | `qiagen:qiaquick-gel-extraction-kit` |
| `q3` | QIAprep Spin Miniprep Kit | <https://www.qiagen.com/us/products/discovery-and-translational-research/dna-rna-purification/dna-purification/plasmid-dna/qiaprep-spin-miniprep-kit> | 2026-12-28 | — | Product page: product title with Cat no. / ID and pack contents, Product Details text | `qiagen:qiaprep-spin-miniprep-kit` |
| `q4` | RNeasy Mini Kit | <https://www.qiagen.com/us/products/discovery-and-translational-research/rna-purification/rna-purification/rneasy-mini-kit/> | 2026-12-28 | — | Product page: product title with Cat no. / ID and pack contents, Product Details text | `qiagen:rneasy-mini-kit` |
| `q5` | MinElute PCR Purification Kit | <https://www.qiagen.com/us/products/discovery-and-translational-research/dna-rna-purification/dna-purification/dna-clean-up/minelute-pcr-purification-kit> | 2026-12-28 | — | Product page: product title with Cat no. / ID and pack contents, Product Details text | `qiagen:minelute-pcr-purification-kit` |
| `q6` | MinElute Reaction Cleanup Kit | <https://www.qiagen.com/us/products/discovery-and-translational-research/dna-rna-purification/dna-purification/dna-clean-up/minelute-reaction-cleanup-kit> | 2026-12-28 | — | Product page: product title with Cat no. / ID and pack contents, Product Details text | `qiagen:minelute-reaction-cleanup-kit` |
| `q7` | QIAEX II Gel Extraction Kit | <https://www.qiagen.com/us/products/discovery-and-translational-research/dna-rna-purification/dna-purification/dna-clean-up/qiaex-ii-system> | 2026-12-28 | — | Product page: product title with Cat no. / ID and pack contents, Product Details text | `qiagen:qiaex-ii-gel-extraction-kit` |
| `q8` | Taq DNA Polymerase (Taq PCR Core Kit) | <https://www.qiagen.com/us/products/discovery-and-translational-research/pcr-qpcr-dpcr/pcr-enzymes-and-kits/end-point-pcr/taq-pcr-core-kit> | 2026-12-28 | — | Product page: product title with Cat no. / ID and pack contents, Product Details text | `qiagen:taq-dna-polymerase` |
| `q9` | HotStarTaq DNA Polymerase | <https://www.qiagen.com/us/products/discovery-and-translational-research/pcr-qpcr-dpcr/pcr-enzymes-and-kits/end-point-pcr/hotstartaq-dna-polymerase> | 2026-12-28 | — | Product page: product title with Cat no. / ID and pack contents, Product Details text | `qiagen:hotstartaq-dna-polymerase` |

## Roche Life Science (`roche`)

- Homepage: <https://lifescience.roche.com/>
- Coverage group: Europe
- Also searched as: Roche, Roche Diagnostics, Roche Applied Science, LightCycler, lifescience.roche.com
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 6 · Source documents: 6
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Curated from the global English product pages of lifescience.roche.com. Material numbers, pack sizes and descriptions come from the Ordering information table; the catalogue is not a complete list of Roche reagents.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `r1` | LightCycler 480 SYBR Green I Master | <https://lifescience.roche.com/global/en/products/others/lightcycler-480-sybr-green-i-master-358112.html> | 2026-12-28 | — | Product page: Ordering information table (Material number, Description, Pack size) and Overview text | `roche:lightcycler-480-sybr-green-i-master` |
| `r2` | LightCycler 480 Probes Master | <https://lifescience.roche.com/global/en/products/others/lightcycler-480-probes-master-358111.html> | 2026-12-28 | — | Product page: Ordering information table (Material number, Description, Pack size) and Overview text | `roche:lightcycler-480-probes-master` |
| `r3` | LightCycler High Resolution Melting Master | <https://lifescience.roche.com/global/en/products/others/lightcycler-480-high-resolution-melting-master-358114.html> | 2026-12-28 | — | Product page: Ordering information table (Material number, Description, Pack size) and Overview text | `roche:lightcycler-high-resolution-melting-master` |
| `r4` | Transcriptor First Strand cDNA Synthesis Kit | <https://lifescience.roche.com/global/en/products/others/transcriptor-first-strand-cdna-synthesis-kit-3683912.html> | 2026-12-28 | — | Product page: Ordering information table (Material number, Description, Pack size) and Overview text | `roche:transcriptor-first-strand-cdna-synthesis-kit` |
| `r5` | High Pure PCR Template Preparation Kit | <https://lifescience.roche.com/global/en/products/others/high-pure-pcr-template-preparation-kit-3684811.html> | 2026-12-28 | — | Product page: Ordering information table (Material number, Description, Pack size) and Overview text | `roche:high-pure-pcr-template-preparation-kit` |
| `r6` | LightCycler FastStart DNA Master HybProbe | <https://lifescience.roche.com/global/en/products/others/lightcycler-faststart-dna-master-hybprobe-355132.html> | 2026-12-28 | — | Product page: Ordering information table (Material number, Description, Pack size) and Overview text | `roche:lightcycler-faststart-dna-master-hybprobe` |

## Solis BioDyne (`solis`)

- Homepage: <https://solisbiodyne.com/>
- Coverage group: Europe
- Also searched as: Solis BioDyne, Solis, Solis BioDyne OÜ, FIREPol, solisbiodyne.com
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 13 · Source documents: 13
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Catalog numbers, package sizes and reagent lists come from the Ordering block and Details tables of the cited English product pages. EUR prices, free-sample offers and bulk-size requests are not included.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `s1` | FIREPol DNA Polymerase | <https://solisbiodyne.com/EN/product/name=FIREPol-DNA-Polymerase> | 2026-12-28 | — | Product page: Ordering block (Available sizes, Catalog number), Details (Reagents Provided / Properties) and Overview | `solis:firepol-dna-polymerase-kit` |
| `s2` | HOT FIREPol DNA Polymerase | <https://solisbiodyne.com/EN/product/name=HOT-FIREPol-DNA-Polymerase> | 2026-12-28 | — | Product page: Ordering block (Available sizes, Catalog number), Details (Reagents Provided / Properties) and Overview | `solis:hot-firepol-dna-polymerase-kit` |
| `s3` | FIREPol Master Mix | <https://solisbiodyne.com/EN/product/name=FIREPol-Master-Mix> | 2026-12-28 | — | Product page: Ordering block (Available sizes, Catalog number), Details (Reagents Provided / Properties) and Overview | `solis:firepol-master-mix` |
| `s4` | FIREPol Master Mix Ready to Load | <https://solisbiodyne.com/EN/product/name=FIREPol-Master-Mix-Ready-to-Load> | 2026-12-28 | — | Product page: Ordering block (Available sizes, Catalog number), Details (Reagents Provided / Properties) and Overview | `solis:firepol-master-mix-ready-to-load` |
| `s5` | HOT FIREPol EvaGreen qPCR Mix Plus | <https://solisbiodyne.com/EN/product/name=HOT-FIREPol-EvaGreen-qPCR-Mix-Plus> | 2026-12-28 | — | Product page: Ordering block (Available sizes, Catalog number), Details (Reagents Provided / Properties) and Overview | `solis:hot-firepol-evagreen-qpcr-mix-plus` |
| `s6` | FIREScript RT cDNA synthesis KIT | <https://solisbiodyne.com/EN/product/name=FIREScript-RT-cDNA-synthesis-KIT> | 2026-12-28 | — | Product page: Ordering block (Available sizes, Catalog number), Details (Reagents Provided / Properties) and Overview | `solis:firescript-rt-cdna-synthesis-kit` |
| `s7` | SOLIScript RT cDNA synthesis KIT | <https://solisbiodyne.com/EN/product/name=SOLIScript-RT-cDNA-synthesis-KIT> | 2026-12-28 | — | Product page: Ordering block (Available sizes, Catalog number), Details (Reagents Provided / Properties) and Overview | `solis:soliscript-rt-cdna-synthesis-kit` |
| `s8` | SOLIScript 1-step Probe Kit | <https://solisbiodyne.com/EN/product/name=SOLIScript-1-step-Probe-Kit> | 2026-12-28 | — | Product page: Ordering block (Available sizes, Catalog number), Details (Reagents Provided / Properties) and Overview | `solis:soliscript-1-step-probe-kit` |
| `s9` | 1 kb DNA Ladder Ready to Load | <https://solisbiodyne.com/EN/product/name=1-kb-DNA-Ladder-Ready-to-Load> | 2026-12-28 | — | Product page: Ordering block (Available sizes, Catalog number), Details (Reagents Provided / Properties) and Overview | `solis:1kb-dna-ladder-ready-to-load` |
| `s10` | 6x DNA Loading Dye Buffer Blue | <https://solisbiodyne.com/EN/product/name=6x-DNA-Loading-Dye-Buffer-Blue> | 2026-12-28 | — | Product page: Ordering block (Available sizes, Catalog number), Details (Reagents Provided / Properties) and Overview | `solis:6x-dna-loading-dye-buffer-blue` |
| `s11` | PCR Grade Water | <https://solisbiodyne.com/EN/product/name=pcr-grade-water> | 2026-12-28 | — | Product page: Ordering block (Available sizes, Catalog number), Details (Reagents Provided / Properties) and Overview | `solis:pcr-grade-water` |
| `s12` | Solis Hot Start HiFi Master Mix | <https://solisbiodyne.com/EN/product/name=solis-hot-start-hifi-master-mix> | 2026-12-28 | — | Product page: Ordering block (Available sizes, Catalog number), Details (Reagents Provided / Properties) and Overview | `solis:solis-hot-start-hifi-master-mix` |
| `s13` | dNTP MIX | <https://solisbiodyne.com/EN/product/name=dNTP-MIX> | 2026-12-28 | — | Product page: Ordering block (Available sizes, Catalog number), Details (Reagents Provided / Properties) and Overview | `solis:dntp-mix` |

## Takara Bio (`takara`)

- Homepage: <https://www.takarabio.com/>
- Coverage group: Asia-Pacific
- Also searched as: TaKaRa, Takara Bio, 宝生物, タカラバイオ, Takara Bio Inc.
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 17 · Source documents: 15
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Curated from the official Japanese catalog (catalog.takara-bio.co.jp). Product names and Takara Codes are given as printed there; English names use the catalog spelling. Local yen prices, campaign prices and stock are not included.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `k1` | TaKaRa Ex Taq | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100003182> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:ex-taq` |
| `k2` | TaKaRa Taq | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100003181> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:taq` |
| `k3` | PrimeSTAR HS DNA Polymerase | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100004616> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:primestar-hs-dna-polymerase` |
| `k4` | PrimeSTAR Max DNA Polymerase | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100005117> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:primestar-max-dna-polymerase` |
| `k5` | PrimeSTAR GXL DNA Polymerase | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100005215> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:primestar-gxl-dna-polymerase` |
| `k6` | PrimeSTAR HS (Premix) | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100005118> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:primestar-hs-premix` |
| `k7` | TB Green Premix Ex Taq II (Tli RNaseH Plus) | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100006658> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:tb-green-premix-ex-taq-ii` |
| `k8` | PrimeScript RT reagent Kit with gDNA Eraser (Perfect Real Time) | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100006536> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:primescript-rt-reagent-kit-with-gdna-eraser` |
| `k9` | DNA Ligation Kit <Mighty Mix> | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100004426> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:dna-ligation-kit-mighty-mix` |
| `k10` | DNA Ligation Kit | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100003414> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:dna-ligation-kit-ver2-1` |
| `k11` | EcoR I | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100003069> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:ecor-i` |
| `k12` | Hind III | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100003084> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:hind-iii` |
| `k13` | DNA Ladder Markers Dye Plus | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100006303> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:dna-ladder-markers-dye-plus-100bp` |
| `k14` | RNAiso Plus | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100005964> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:rnaiso-plus` |
| `k15` | PCR Premix reagent series (2×Premix PCR Solution) | <https://catalog.takara-bio.co.jp/product/basic_info.php?unitid=U100003224> | 2026-12-28 | — | Product page: product code table (製品コード/容量), contents section (内容) and storage conditions | `takara:premix-taq-takara-taq-version-2`, `takara:premix-taq-ex-taq-version-2`, `takara:one-shot-la-pcr-mix-ver-2` |

## Thermo Fisher Scientific (`thermo-fisher`)

- Homepage: <https://www.thermofisher.com/>
- Coverage group: North America
- Also searched as: ThermoFisher, Thermo Fisher, Thermo Scientific, Invitrogen, Applied Biosystems, Gibco
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 19 · Source documents: 19
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Covers products sold under the Invitrogen, Thermo Scientific and Applied Biosystems brands; the brand is kept on each product. Fields come from the Specifications table and the Contents & Storage list of the cited product pages. Prices, promotions and stock are not included.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `t1` | DreamTaq DNA Polymerase (5 U/μL) Colorless | <https://www.thermofisher.com/order/catalog/product/EP0701> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:dreamtaq-dna-polymerase-colorless` |
| `t2` | DreamTaq DNA Polymerase (5 U/μL) Green | <https://www.thermofisher.com/order/catalog/product/EP0711> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:dreamtaq-dna-polymerase-green` |
| `t3` | DreamTaq PCR Master Mixes (2X) Green | <https://www.thermofisher.com/order/catalog/product/K1081> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:dreamtaq-pcr-master-mix-green` |
| `t4` | Platinum SuperFi II DNA Polymerase | <https://www.thermofisher.com/order/catalog/product/12361010> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:platinum-superfi-ii-dna-polymerase` |
| `t5` | Platinum SuperFi II PCR Master Mixes Colorless | <https://www.thermofisher.com/order/catalog/product/12368010> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:platinum-superfi-ii-pcr-master-mix-colorless` |
| `t6` | Platinum SuperFi II PCR Master Mixes Green | <https://www.thermofisher.com/order/catalog/product/12369010> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:platinum-superfi-ii-pcr-master-mix-green` |
| `t7` | Platinum II Taq Hot-Start DNA Polymerase | <https://www.thermofisher.com/order/catalog/product/14966001> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:platinum-ii-taq-hot-start-dna-polymerase` |
| `t8` | Platinum II Hot-Start PCR Master Mixes (2X) | <https://www.thermofisher.com/order/catalog/product/14000012> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:platinum-ii-hot-start-pcr-master-mix` |
| `t9` | Platinum Taq DNA Polymerase, High Fidelity | <https://www.thermofisher.com/order/catalog/product/11304011> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:platinum-taq-dna-polymerase-high-fidelity` |
| `t10` | Platinum Multiplex PCR Master Mix | <https://www.thermofisher.com/order/catalog/product/4464270> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:platinum-multiplex-pcr-master-mix` |
| `t11` | AmpliTaq Gold 360 DNA Polymerase | <https://www.thermofisher.com/order/catalog/product/4398813> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:amplitaq-gold-360-dna-polymerase` |
| `t12` | Platinum PCR SuperMix High Fidelity | <https://www.thermofisher.com/order/catalog/product/12532024> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:platinum-pcr-supermix-high-fidelity` |
| `t13` | T4 DNA Ligase (5 U/μL) | <https://www.thermofisher.com/order/catalog/product/EL0011> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:t4-dna-ligase` |
| `t14` | FastDigest EcoRI | <https://www.thermofisher.com/order/catalog/product/FD0274> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:fastdigest-ecori` |
| `t15` | GeneRuler 1 kb Plus DNA Ladder | <https://www.thermofisher.com/order/catalog/product/SM1331> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:generuler-1kb-plus-dna-ladder` |
| `t16` | dNTP Mix (10 mM each) | <https://www.thermofisher.com/order/catalog/product/R0192> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:dntp-mix-10mm` |
| `t17` | GeneJET Plasmid Miniprep Kit | <https://www.thermofisher.com/order/catalog/product/K0502> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:genejet-plasmid-miniprep-kit` |
| `t18` | GeneJET Gel Extraction Kit | <https://www.thermofisher.com/order/catalog/product/K0691> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:genejet-gel-extraction-kit` |
| `t19` | RevertAid First Strand cDNA Synthesis Kit | <https://www.thermofisher.com/order/catalog/product/K1621> | 2026-12-28 | — | Product page: catalog number table, Specifications and Contents & Storage | `thermo-fisher:revertaid-first-strand-cdna-synthesis-kit` |

## TOYOBO (`toyo`)

- Homepage: <https://www.toyobo-global.com/>
- Coverage group: Asia-Pacific
- Also searched as: Toyobo, TOYOBO, TOYOBO CO., LTD., 東洋紡, toyobo-global.com, KOD
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 12 · Source documents: 11
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Curated from the English product pages of toyobo-global.com. Catalog codes (Code No.) and descriptions come from the product pages; package sizes are listed only where the page states them, otherwise they are recorded as missing.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `y1` | KOD One PCR Master Mix / KOD One PCR Master Mix -Blue- | <https://www.toyobo-global.com/products/lifescience/products/pcr_020/index.html> | 2026-12-28 | — | Product page: Code No., Description, Features list | `toyo:kod-one-pcr-master-mix` |
| `y2` | KOD -Plus- | <https://www.toyobo-global.com/products/lifescience/products/pcr_001/index.html> | 2026-12-28 | — | Product page: Code No., Description, Features list | `toyo:kod-plus-dna-polymerase` |
| `y3` | KOD -Plus- Neo | <https://www.toyobo-global.com/products/lifescience/products/pcr_016/index.html> | 2026-12-28 | — | Product page: Code No., Description, Features list | `toyo:kod-plus-neo-dna-polymerase` |
| `y4` | KOD FX | <https://www.toyobo-global.com/products/lifescience/products/pcr_002/index.html> | 2026-12-28 | — | Product page: Code No., Description, Features list | `toyo:kod-fx-dna-polymerase` |
| `y5` | KOD Dash | <https://www.toyobo-global.com/products/lifescience/products/pcr_003/index.html> | 2026-12-28 | — | Product page: Code No., Description, Features list | `toyo:kod-dash-dna-polymerase` |
| `y6` | KOD FLEX PCR Master Mix | <https://www.toyobo-global.com/products/lifescience/products/pcr_021/index.html> | 2026-12-28 | — | Product page: Code No., Description, Features list | `toyo:kod-flex-pcr-master-mix` |
| `y7` | KOD Long PCR Master Mix | <https://www.toyobo-global.com/products/lifescience/products/pcr_022/index.html> | 2026-12-28 | — | Product page: Code No., Description, Features list | `toyo:kod-long-pcr-master-mix` |
| `y8` | ReverTra Ace -α- | <https://www.toyobo-global.com/products/lifescience/products/pcr_009/index.html> | 2026-12-28 | — | Product page: Code No., Description, Features list | `toyo:revertra-ace-alpha-kit` |
| `y9` | ReverTra Ace | <https://www.toyobo-global.com/products/lifescience/products/mod_001/index.html> | 2026-12-28 | — | Product page: Code No., Description, Features list | `toyo:revertra-ace` |
| `y10` | TArget Clone / TArget Clone -Plus- | <https://www.toyobo-global.com/products/lifescience/products/clon_010/index.html> | 2026-12-28 | — | Product page: Code No., Description, Features list | `toyo:targt-clone`, `toyo:targt-clone-plus` |
| `y11` | 10xA-attachment mix | <https://www.toyobo-global.com/products/lifescience/products/clon_004/index.html> | 2026-12-28 | — | Product page: Code No., Description, Features list | `toyo:10x-a-attachment-mix` |

## TransGen Biotech (`transgen`)

- Homepage: <https://www.transgenbiotech.com/>
- Coverage group: Asia-Pacific
- Also searched as: TransGen, TransGen Biotech, 全式金, Beijing TransGen Biotech, transgenbiotech.com
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 9 · Source documents: 9
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Curated from the English product pages of transgenbiotech.com. The enzyme and SuperMix pages list the full catalog number (for example AP221-21) with the available specifications; the application-reference pages (AT311, AT341, AQ601, CU101, ER101) state the product code only, so the catalog-number suffix and pack size are recorded as missing. Prices are not included.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `g1` | PerfectStart Taq DNA Polymerase | <https://www.transgenbiotech.com/dna_polymerase/2456.html> | 2026-12-28 | — | Product page: catalog number / specification block, Product Details text and Features list | `transgen:perfectstart-taq-dna-polymerase` |
| `g2` | TransStart FastPfu DNA Polymerase | <https://www.transgenbiotech.com/dna_polymerase/2457.html> | 2026-12-28 | — | Product page: catalog number / specification block, Product Details text and Features list | `transgen:transstart-fastpfu-dna-polymerase` |
| `g3` | TransStart FastPfu Fly DNA Polymerase | <https://www.transgenbiotech.com/dna_polymerase/2458.html> | 2026-12-28 | — | Product page: catalog number / specification block, Product Details text and Features list | `transgen:transstart-fastpfu-fly-dna-polymerase` |
| `g4` | 2×TransFast Taq PCR SuperMix (+dye) | <https://www.transgenbiotech.com/pcr_mix/2534.html> | 2026-12-28 | — | Product page: catalog number / specification block, Product Details text and Features list | `transgen:2xtransfast-taq-pcr-supermix-dye` |
| `g5` | TransScript One-Step gDNA Removal and cDNA Synthesis SuperMix (AT311) | <https://www.transgenbiotech.com/application_reference_at311.html> | 2026-12-28 | — | Product page: catalog number / specification block, Product Details text and Features list | `transgen:transscript-one-step-gdna-removal-cdna-synthesis-supermix` |
| `g6` | TransScript All-in-One First-Strand cDNA Synthesis SuperMix (AT341) | <https://www.transgenbiotech.com/application_reference_at341.html> | 2026-12-28 | — | Product page: catalog number / specification block, Product Details text and Features list | `transgen:transscript-all-in-one-first-strand-cdna-synthesis-supermix` |
| `g7` | PerfectStart Green qPCR SuperMix (AQ601) | <https://www.transgenbiotech.com/application_reference_aq601.html> | 2026-12-28 | — | Product page: catalog number / specification block, Product Details text and Features list | `transgen:perfectstart-green-qpcr-supermix` |
| `g8` | pEASY-Uni Seamless Cloning and Assembly Kit (CU101) | <https://www.transgenbiotech.com/application_reference_cu101.html> | 2026-12-28 | — | Product page: catalog number / specification block, Product Details text and Features list | `transgen:peasy-uni-seamless-cloning-and-assembly-kit` |
| `g9` | EasyPure RNA Kit (ER101) | <https://www.transgenbiotech.com/application_reference_er101.html> | 2026-12-28 | — | Product page: catalog number / specification block, Product Details text and Features list | `transgen:easypure-rna-kit` |

## Vazyme Biotech (`vazyme`)

- Homepage: <https://www.vazymeglobal.com/>
- Coverage group: Asia-Pacific
- Also searched as: Vazyme, Vazyme Biotech, 诺唯赞, vazymeglobal.com, vazyme.com
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 21 · Source documents: 14
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Catalog entries (product names, item numbers, catalog numbers and package sizes) come from the official product-center catalog of vazymeglobal.com. The listing does not publish enzyme concentrations or component tables, so those fields are recorded as missing rather than taken from resellers. The site certificate did not validate for plain HTTP clients during curation; the pages were read in a browser session.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `v1` | Conventional PCR | <https://www.vazymeglobal.com/product-center/conventional-pcr> | 2026-12-28 | — | Subcategory product listing (name, item no, catalog numbers with package sizes) from the official product-center catalog | `vazyme:p101` |
| `v2` | High-Fidelity PCR | <https://www.vazymeglobal.com/product-center/high-fidelity-pcr> | 2026-12-28 | — | Subcategory product listing (name, item no, catalog numbers with package sizes) from the official product-center catalog | `vazyme:p505`, `vazyme:p515`, `vazyme:p516`, `vazyme:p520`, `vazyme:p521` |
| `v3` | Hot Start PCR | <https://www.vazymeglobal.com/product-center/hot-start-pcr> | 2026-12-28 | — | Subcategory product listing (name, item no, catalog numbers with package sizes) from the official product-center catalog | `vazyme:p132` |
| `v4` | Rapid PCR | <https://www.vazymeglobal.com/product-center/rapid-pcr> | 2026-12-28 | — | Subcategory product listing (name, item no, catalog numbers with package sizes) from the official product-center catalog | `vazyme:p222` |
| `v5` | Direct PCR | <https://www.vazymeglobal.com/product-center/direct-pcr> | 2026-12-28 | — | Subcategory product listing (name, item no, catalog numbers with package sizes) from the official product-center catalog | `vazyme:pd111` |
| `v6` | PCR-Related | <https://www.vazymeglobal.com/product-center/pcr-related> | 2026-12-28 | — | Subcategory product listing (name, item no, catalog numbers with package sizes) from the official product-center catalog | `vazyme:p031` |
| `v7` | RT-qPCR SuperMix | <https://www.vazymeglobal.com/product-center/rt-qpcr-supermix> | 2026-12-28 | — | Subcategory product listing (name, item no, catalog numbers with package sizes) from the official product-center catalog | `vazyme:r333` |
| `v8` | Reverse Transcription Related | <https://www.vazymeglobal.com/product-center/reverse-transcription-related> | 2026-12-28 | — | Subcategory product listing (name, item no, catalog numbers with package sizes) from the official product-center catalog | `vazyme:r301` |
| `v9` | Dye-Based qPCR | <https://www.vazymeglobal.com/product-center/dye-based-qpcr> | 2026-12-28 | — | Subcategory product listing (name, item no, catalog numbers with package sizes) from the official product-center catalog | `vazyme:q312`, `vazyme:q712` |
| `v10` | Probe-Based qPCR | <https://www.vazymeglobal.com/product-center/probe-based-qpcr> | 2026-12-28 | — | Subcategory product listing (name, item no, catalog numbers with package sizes) from the official product-center catalog | `vazyme:qn222`, `vazyme:qn213` |
| `v11` | Seamless Cloning | <https://www.vazymeglobal.com/product-center/seamless-cloning> | 2026-12-28 | — | Subcategory product listing (name, item no, catalog numbers with package sizes) from the official product-center catalog | `vazyme:c115` |
| `v12` | Traditional/TA Cloning | <https://www.vazymeglobal.com/product-center/traditional-ta-cloning> | 2026-12-28 | — | Subcategory product listing (name, item no, catalog numbers with package sizes) from the official product-center catalog | `vazyme:c301` |
| `v13` | DNA Marker | <https://www.vazymeglobal.com/product-center/dna-marker> | 2026-12-28 | — | Subcategory product listing (name, item no, catalog numbers with package sizes) from the official product-center catalog | `vazyme:md102`, `vazyme:md104` |
| `v14` | Nucleic Acid Stain | <https://www.vazymeglobal.com/product-center/nucleic-acid-stain> | 2026-12-28 | — | Subcategory product listing (name, item no, catalog numbers with package sizes) from the official product-center catalog | `vazyme:gr501` |

## Yeasen Biotechnology (`yeasen`)

- Homepage: <https://www.yeasen.com/>
- Coverage group: Asia-Pacific
- Also searched as: Yeasen, Yeasen Biotechnology, 翌圣, 翌圣生物, yeasen.com
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 8 · Source documents: 8
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Curated from the official Chinese product pages of yeasen.com; product titles are the English names printed on those pages. Catalog numbers (产品货号) and package sizes come from the ordering table. CNY prices, promotions and stock are not included. Two non-PCR laboratory reagents (basement membrane matrix and fetal bovine serum) are listed because they are part of the same catalog.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `n1` | Hieff UNICON ColorGPS qPCR SYBR Green Master Mix (No Rox) | <https://www.yeasen.com/products/detail/13274> | 2026-12-28 | — | Product page: catalog-number table (产品货号 / 规格) and product introduction (产品介绍) | `yeasen:hieff-unicon-colorgps-qpcr-sybr-green-master-mix-no-rox` |
| `n2` | Hieff UNICON Universal Blue qPCR SYBR Green Master Mix | <https://www.yeasen.com/products/detail/1706> | 2026-12-28 | — | Product page: catalog-number table (产品货号 / 规格) and product introduction (产品介绍) | `yeasen:hieff-unicon-universal-blue-qpcr-sybr-green-master-mix` |
| `n3` | Hifair AdvanceFast One-step RT-gDNA Digestion SuperMix for qPCR | <https://www.yeasen.com/products/detail/5766> | 2026-12-28 | — | Product page: catalog-number table (产品货号 / 规格) and product introduction (产品介绍) | `yeasen:hifair-advancefast-one-step-rt-gdna-digestion-supermix` |
| `n4` | 2× Hieff Ultra-Rapid II HotStart PCR Master Mix | <https://www.yeasen.com/products/detail/12803> | 2026-12-28 | — | Product page: catalog-number table (产品货号 / 规格) and product introduction (产品介绍) | `yeasen:hieff-ultra-rapid-ii-hotstart-pcr-master-mix` |
| `n5` | Hieff NGS EvoMax RNA Library Prep Kit (dNTP) | <https://www.yeasen.com/products/detail/10088> | 2026-12-28 | — | Product page: catalog-number table (产品货号 / 规格) and product introduction (产品介绍) | `yeasen:evomax-rna-library-prep-kit-dntp` |
| `n6` | Hieff NGS In-Situ DNA Binding Profiling Library Prep Kit for Illumina V2 | <https://www.yeasen.com/products/detail/12776> | 2026-12-28 | — | Product page: catalog-number table (产品货号 / 规格) and product introduction (产品介绍) | `yeasen:hieff-ngs-in-situ-dna-binding-profiling-library-prep-kit-v2` |
| `n7` | Ceturegel Matrix LDEV-Free | <https://www.yeasen.com/products/detail/1968> | 2026-12-28 | — | Product page: catalog-number table (产品货号 / 规格) and product introduction (产品介绍) | `yeasen:ceturegel-matrix-ldev-free` |
| `n8` | Fetal Bovine Serum Gold Pro | <https://www.yeasen.com/products/detail/13379> | 2026-12-28 | — | Product page: catalog-number table (产品货号 / 规格) and product introduction (产品介绍) | `yeasen:fetal-bovine-serum-gold-pro` |

## Zymo Research (`zymo`)

- Homepage: <https://www.zymoresearch.com/>
- Coverage group: North America
- Also searched as: Zymo, Zymo Research Corporation, zymoresearch.com
- Catalog version: 2026-12-28
- Retrieval date: 2026-12-28
- Products: 6 · Source documents: 6
- Redistribution basis: Catalog facts (names, identifiers, sizes, specifications) compiled from the official pages cited in sources; descriptions are original GeneCraft text. Factual identifiers and independently written fields only; no vendor text, images or logos are redistributed. See docs/reagent-sources.md.
- Limitations and normalization: Catalog numbers, pack sizes and catalogue descriptions come from the ordering table of each cited product page. Prices, promotions and bundle offers are not included.
- Recorded coverage gap: none

| Source | Document | URL | Retrieved | Revision | Fields supported | Products |
|---|---|---|---|---|---|---|
| `z1` | ZymoPURE II Plasmid Miniprep Kit | <https://www.zymoresearch.com/products/zymopure-ii-plasmid-miniprep-kit> | 2026-12-28 | — | Product page: ordering table (Cat #, Name, Size), Description and specifications | `zymo:zymopure-ii-plasmid-miniprep-kit` |
| `z2` | ZymoPURE II Plasmid Midiprep Kit | <https://www.zymoresearch.com/products/zymopure-ii-plasmid-midiprep-kit> | 2026-12-28 | — | Product page: ordering table (Cat #, Name, Size), Description and specifications | `zymo:zymopure-ii-plasmid-midiprep-kit` |
| `z3` | Zymoclean Gel DNA Recovery Kit | <https://www.zymoresearch.com/products/zymoclean-gel-dna-recovery-kit> | 2026-12-28 | — | Product page: ordering table (Cat #, Name, Size), Description and specifications | `zymo:zymoclean-gel-dna-recovery-kit` |
| `z4` | DNA Clean & Concentrator-5 | <https://www.zymoresearch.com/products/dna-clean-concentrator-5> | 2026-12-28 | — | Product page: ordering table (Cat #, Name, Size), Description and specifications | `zymo:dna-clean-concentrator-5` |
| `z5` | DNA/RNA Shield | <https://www.zymoresearch.com/products/dna-rna-shield> | 2026-12-28 | — | Product page: ordering table (Cat #, Name, Size), Description and specifications | `zymo:dna-rna-shield` |
| `z6` | Quick-RNA Miniprep Kit | <https://www.zymoresearch.com/products/quick-rna-miniprep-kit> | 2026-12-28 | — | Product page: ordering table (Cat #, Name, Size), Description and specifications | `zymo:quick-rna-miniprep-kit` |

