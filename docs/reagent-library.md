# Reagent library: manufacturer catalogs, My Reagents and project snapshots

GeneCraft keeps a searchable reagent catalog made of **data-only packages**, one per
manufacturer, and lets each researcher keep a personal list of the products actually used in the
lab. Projects store a snapshot of every referenced reagent so that reopening a project shows the
same information after a catalog changes or a provider is disabled or removed.

Everything described here works offline. No executable extensions are loaded, nothing is
downloaded at startup and no request is sent to a vendor from the application.

- [Where things live](#where-things-live)
- [Using the library](#using-the-library)
- [Package format (schema 1)](#package-format-schema-1)
- [Bundled packages and `index.json`](#bundled-packages-and-indexjson)
- [Local packages](#local-packages)
- [My Reagents (`my_reagents.json`)](#my-reagents-my_reagentsjson)
- [Project snapshots (`reagents.snap`)](#project-snapshots-reagentssnap)
- [Command line validation](#command-line-validation)
- [Catalog sources and attribution](#catalog-sources-and-attribution)
- [Future Tm integration contract](#future-tm-integration-contract)

## Where things live

| What | Location | Notes |
| --- | --- | --- |
| Bundled catalogs | `assets/reagents/<provider-id>/package.json` + `assets/reagents/index.json` | Embedded at build time by `build.rs`; SHA-256 verified at startup |
| Local catalogs | `<config>/reagents/packages/*.json` | Same schema; validated before activation |
| My Reagents | `<config>/my_reagents.json` | Written atomically (temporary file + rename) |
| Project snapshots | `<project-folder>/reagents.snap` | One file per project folder, JSON |
| Provider selection | `reagent_providers` key in `settings.db` | Saved by stable provider id |
| Source table | `docs/reagent-sources.md` | Generated from the registry (`--reagent-sources`) |

`<config>` is the user configuration folder (`~/.config/genecraft` on Linux,
`~/Library/Application Support/GeneCraft` on macOS, `%APPDATA%\GeneCraft` on Windows;
`GENECRAFT_CONFIG_DIR` overrides it on all platforms).

## Using the library

### Edit → Preferences → Reagents

Lists every installed provider with a search box (name, brand, alias, coverage group), an
independent on/off toggle, the catalog version, the number of products and sources, and any
diagnostics; a local package that failed validation is listed as not loaded with its error.
**Refresh** re-scans the bundled and local packages without restarting GeneCraft.

- A fresh install — and an upgrade that has no saved provider preference — enables exactly
  `neb`, `thermo-fisher` and `takara`.
- Choices are saved by stable provider id. **Disabling every provider is a valid choice and
  survives a restart** (search then shows only My Reagents).
- A provider installed later (a new bundled package or a local package) starts **disabled** and
  is never silently enabled by an update.
- **Reset to defaults** restores only the provider selection (`neb`, `thermo-fisher`, `takara`);
  it does not touch My Reagents, project snapshots or other preferences.

### Tools → Reagent Library

Opens the `reagents` dialog (`genecraft --dialog reagents`). It has four sections:

1. **Catalog** — searches the enabled providers by product name, alias, brand, catalog number and
   package SKU, filters by category (enzyme, buffer, master mix, kit, reagent) and groups results
   by manufacturer. A product shows its brand, family, variants with package sizes, reported
   values with units, kit membership (components are clickable) and the documented reaction
   buffer, its source document with link, retrieval date, revision and field locator, and the
   list of missing information. Related products (a kit component, the kit a product belongs to,
   or its recommended buffer) are links that open that product's record. From here a product can
   be copied into My Reagents (where it can be edited and favourited) or recorded in the current
   project as a snapshot.
2. **My Reagents** — available independently of the provider switches. Create a custom product
   with a custom manufacturer, edit any field, set favourites, remove entries, export the list as
   JSON text and import an exported list. Copied vendor records keep their source lineage (the
   provider, product id, catalog version, source URL and copy date) and editing never writes back
   to the catalog. A failed save is shown with a **Retry** button and the edited list stays in
   memory.
3. **Project snapshots** — lists the reagents recorded in the current project folder with the
   recorded catalog version next to the installed version. A snapshot stays readable when its
   provider is disabled, removed or upgraded. **Check for updates** first shows a preview of the
   differences between the recorded copy and the installed product; only **Apply refresh**
   replaces the recorded copy (and does so only after the preview), while **Keep recorded copy**
   leaves it untouched. User notes and overrides are always kept.
4. **Ladders** — the DNA ladders offered by **Simulate Agarose Gel**. The built-in 1 kb ladder is
   always listed; register your own with a name and band sizes in bp (separated by spaces or
   commas). The ladders are stored in `my_ladders.json` in the configuration folder and loaded
   like My Reagents; a list that cannot be read is reported and blocks edits until it is fixed,
   so a damaged file is never overwritten.

When every provider is disabled the Catalog section shows an empty state that explains how to
enable providers or use My Reagents. The interface is translated into English, Simplified Chinese
and Japanese; all controls are reachable with Tab and activated with Space/Enter, and the dialog
adapts to narrow windows.

## Package format (schema 1)

A package is one UTF-8 JSON file. Unknown fields are ignored; missing required fields and broken
references are reported as diagnostics and the package is not activated. Example (abridged):

```json
{
  "schema": 1,
  "provider": {
    "id": "acme",
    "name": "Acme Reagents",
    "brand": "Acme",
    "aliases": ["Acme", "Acme Bio"],
    "region": "Europe",
    "homepage": "https://acme.example/",
    "version": "2026-12-28",
    "retrieved": "2026-12-28",
    "license": "Catalog facts compiled from the cited official pages; descriptions are original GeneCraft text.",
    "redistribution": "Factual identifiers and independently written fields only.",
    "notes": "Limitations and normalization notes.",
    "gap": null
  },
  "sources": [
    {
      "id": "s1",
      "url": "https://acme.example/products/polymerase",
      "title": "Acme DNA Polymerase",
      "retrieved": "2026-12-28",
      "revision": null,
      "locator": "Product page: catalog number table and Specifications"
    }
  ],
  "products": [
    {
      "id": "acme:kit-1",
      "sku": "A100",
      "name": "Acme PCR Kit",
      "brand": "Acme",
      "family": "PCR kits",
      "category": "kit",
      "description": "Original GeneCraft wording.",
      "source": "s1",
      "aliases": ["Acme kit"],
      "variants": [{"sku": "A100", "size": "100 reactions"}],
      "components": ["acme:pol-1", "acme:buf-1"],
      "kit_of": null,
      "buffer": null,
      "attributes": [{"name": "reactions", "value": "100"}],
      "missing": ["storage temperature"],
      "retired": false
    }
  ]
}
```

### Provider manifest

| Field | Required | Meaning |
| --- | --- | --- |
| `id` | yes | Stable provider id: lower-case ASCII letters, digits and `-` only. Never translated. |
| `name`, `brand` | `name` yes | Display name and default brand of the products. |
| `aliases` | no | Additional search terms for the manufacturer (storefronts, sub-brands, transliterations). |
| `region` | no | Planning group: `North America`, `Europe` or `Asia-Pacific`. Not a legal domicile or a restriction. |
| `homepage` | no | Manufacturer home page. |
| `version`, `retrieved` | recommended | Catalog version string and retrieval date (`YYYY-MM-DD`). The version is recorded with snapshots so a project can show which catalog revision it used. |
| `license`, `redistribution` | recommended | Redistribution basis shown in the detail view and in `docs/reagent-sources.md`. |
| `notes`, `gap` | no | Limitations / normalization notes, and a recorded coverage gap when a source could not be verified. A package with no products must record a gap. |

### Sources

Each source document has a stable `id` (unique within the package), an `http(s)` `url`, a
`title`, a `retrieved` date (`YYYY-MM-DD`, calendar-checked), an optional document `revision`
(when the page states one) and a field-level `locator` (the table, section or PDF page the
record's fields come from). Product `source` fields refer to these ids; the detail view, the
snapshot and `docs/reagent-sources.md` all show the same id.

### Products

| Field | Meaning |
| --- | --- |
| `id` | Namespaced identifier `<provider-id>:<slug>`, independent of translated names and list order. |
| `sku` | Primary vendor catalog number (non-empty). |
| `name`, `brand`, `family` | Product name, brand (for example `Invitrogen` inside Thermo Fisher) and product family. |
| `category` | `enzyme`, `buffer`, `master-mix` (alias `mastermix`), `kit`, `reagent`, or another free code. |
| `description` | Original GeneCraft wording, not vendor marketing text. |
| `source` | Source id of the document this record cites. |
| `aliases` | Additional search names. |
| `variants` | Package sizes: `{"sku": "M0491S", "size": "100 units"}`. A size may be `null` when the page gives only one catalog number with selectable sizes. |
| `components` | Product ids (same package) of the individually addressable kit components. |
| `kit_of` | Product id of the kit this item belongs to; the kit must list it in `components`. |
| `buffer` | Product id of the documented reaction buffer; it must exist in the package and its category must be `buffer`. |
| `attributes` | Reported values as `{"name": ..., "value": ...}` pairs, with units and basis in the value (for example `concentration` `5 units/µL`, or `MgCl2 final concentration` `1.5 or 2.5 mM`). A stock concentration and a working concentration are distinct names. |
| `missing` | What the source does not disclose or what the page could not verify. Undisclosed is never written as zero, an estimate or a default. |
| `retired` | `true` for a discontinued product; retired products are hidden from search. |

### Validation rules

`parse_package` and `validate_package` (in `src/reagents.rs`) check, offline:

- `schema` equals `1` — any other value gives *unsupported package schema*;
- required provider, source and product fields; `YYYY-MM-DD` dates that are real calendar dates;
- `http(s)` source URLs; unique source ids within a package;
- provider id characters and the `<provider-id>:` product id prefix;
- duplicate product ids and duplicate SKUs inside one package (case-insensitive);
- every product's `source` exists; every `components`, `kit_of` and `buffer` reference exists,
  and buffers are buffers; `kit_of` points back from the kit's `components`;
- packages with no products must record a provider `gap`.

## Bundled packages and `index.json`

`assets/reagents/index.json` lists the bundled packages in a stable order:

```json
{
  "schema": 1,
  "note": "Bundled reagent catalog packages. sha256 is the hex SHA-256 of the package.json file; the application verifies it at startup.",
  "packages": [
    {"id": "neb", "name": "New England Biolabs (NEB)", "file": "neb/package.json", "sha256": "…", "products": 18, "sources": 18}
  ]
}
```

`build.rs` reads the index at compile time and generates `$OUT_DIR/reagent_packages.rs` with one
entry per package: provider id, relative file, SHA-256 and the package text (`include_str!`).
`Registry::bundled()` parses each embedded package and compares its SHA-256 with the index; a
mismatch or a parse error becomes a diagnostic and the other packages stay available. Adding a
provider requires only a new package directory, an entry in the index and attribution in
`docs/reagent-sources.md` — no Rust match arm or UI branch.

The 18 bundled providers are `neb`, `thermo-fisher`, `promega`, `bio-rad`, `zymo`, `idt`,
`qiagen`, `roche`, `merck`, `jena-bioscience`, `solis`, `eurx`, `takara`, `vazyme`, `transgen`,
`toyo`, `yeasen` and `bioneer`. `neb`, `thermo-fisher` and `takara` are enabled on a fresh
install. `docs/reagent-sources.md` lists every product, source, retrieval date and coverage gap.

## Local packages

Put extra or private packages in `<config>/reagents/packages/*.json` (same schema, one package per
file). They are loaded with the bundled ones at startup by `Registry::installed`:

- each file is validated on its own; a broken file produces a fatal diagnostic that names the
  file and the problem (for example `unsupported package schema 7`, `source "nope" does not
  exist`, `kit component "acme:missing" is not a product of this package`, `catalog number A101
  is used by both …`) and never stops startup or disables unrelated providers;
- a local package whose provider id is already provided by a bundled package is rejected as a
  duplicate;
- a newly installed local provider starts disabled: enable it in **Preferences → Reagents**;
- removing the file (or the directory) removes the provider on the next start; its products
  disappear from new searches, while personal copies and project snapshots remain readable.

A small synthetic test package (`acme`) lives in the unit tests of `src/reagents.rs` and is not
part of the production registry; the tests add it as a local package, disable/update/remove it and
confirm no application code changes are needed.

## My Reagents (`my_reagents.json`)

```json
{
  "schema": 1,
  "reagents": [
    {
      "id": "my:lab-taq-mix",
      "name": "Lab Taq Mix",
      "brand": "Our Lab",
      "family": "PCR master mixes",
      "category": "master-mix",
      "sku": "LAB-001",
      "description": "In-house 2x mix.",
      "favorite": true,
      "aliases": ["house mix"],
      "attributes": [{"name": "working concentration", "value": "1x"}],
      "lineage": {
        "provider": "promega",
        "product_id": "promega:gotaq-g2-dna-polymerase",
        "catalog_version": "2026-12-28",
        "source_url": "https://www.promega.com/products/pcr/taq-polymerase/gotaq-g2-dna-polymerase/",
        "copied_at": "2026-12-28"
      }
    }
  ]
}
```

- Ids are `my:<slug>` and stay stable when the name is edited.
- `lineage` is `null` for a custom entry and records where a copied vendor product came from;
  catalog updates never overwrite personal entries.
- The library is written atomically: the JSON goes to `my_reagents.json.tmp` and is renamed over
  the library file. If writing fails (for example a read-only folder) the error is shown with a
  **Retry** action and the entries stay in memory.
- **Export** produces the same document as text; **Import** accepts such a document, renumbers
  colliding ids (`my:name-2`, …) and rejects documents with a wrong schema or malformed entries.
- An existing library file that cannot be read or parsed — invalid JSON or UTF-8, an unsupported
  schema, a missing `reagents` array, an entry that is not an object or has no name, a duplicate
  id — is reported with **Retry** and never overwritten: creating, copying, editing, importing
  and removing entries is refused until a reload succeeds. A missing file is an empty library and
  an empty `reagents` array is valid.

## Project snapshots (`reagents.snap`)

A snapshot records a reagent referenced by a project at the moment it is added:

```json
{
  "schema": 1,
  "snapshots": [
    {
      "snapshot_id": "snap:solis-firepol-dna-polymerase-kit",
      "recorded_version": "2026-12-28",
      "recorded_at": "2026-12-28",
      "note": "Used for the 2 kb colony PCR.",
      "overrides": [{"name": "working concentration", "value": "1.25 U per 50 µl"}],
      "provider": {"id": "solis", "name": "Solis BioDyne", "…": "…"},
      "source": {"id": "s1", "url": "https://solisbiodyne.com/EN/product/name=FIREPol-DNA-Polymerase", "title": "FIREPol DNA Polymerase", "retrieved": "2026-12-28", "revision": null, "locator": "…"},
      "product": {"id": "solis:firepol-dna-polymerase-kit", "sku": "01-01-KIT-0000S", "name": "FIREPol DNA Polymerase", "…": "…"}
    }
  ]
}
```

- The file stores a full copy of the product, its provider manifest and its source document, so
  it stays readable when the provider is disabled, removed or upgraded.
- The recorded version is shown next to the version currently installed. **Refresh** computes a
  preview first (changed name, SKU, description, reported values, missing list, kit components,
  category, source link, catalog version — or *the product is no longer in the installed
  catalogs*); the recorded copy is replaced only when the user confirms, and `note` and
  `overrides` are always preserved.
- Recording the same product id again selects the existing snapshot and leaves its contents,
  catalog version, timestamp, note and overrides unchanged. Moving it to the installed catalog is
  the explicit **Check for updates** → **Apply refresh** flow described above.
- The file is written atomically (`reagents.snap.tmp` + rename). A project folder without the
  file simply has no snapshots; an empty `snapshots` array is valid.
- An existing snapshot file that cannot be read or parsed — invalid JSON or UTF-8, an unsupported
  schema, a missing `snapshots` array, an incomplete or malformed entry, a missing `snapshot_id`
  or duplicate ids — is reported with **Retry**. Recording, editing notes, refreshing, removing
  and saving are refused and the file is left byte-for-byte untouched until a reload succeeds.

## Command line validation

```sh
# Validate the bundled packages (and local packages of DIR, or of <config>/reagents/packages
# when DIR is omitted); print the coverage report per provider and category; exit 1 on diagnostics.
genecraft --validate-reagents [DIR]

# Regenerate docs/reagent-sources.md from the bundled registry.
genecraft --reagent-sources > docs/reagent-sources.md
```

`--validate-reagents` prints one line per provider (products, sources, categories, records with
missing fields, kits with addressable components, product–buffer links, recorded gap), the
diagnostics and the result of the cross-package checks (unique provider/product ids, variants,
non-empty values, every source cited). Routine CI does not contact vendor websites: the
packages are the offline result of the live source collection, and the retrieval dates, source
ids and locators in each package record when and where each field was verified.

## Catalog sources and attribution

`docs/reagent-sources.md` is generated from the registry. It is grouped by manufacturer and lists,
for each provider, its products, catalog version, retrieval date, redistribution basis,
limitations, recorded gaps and a table of source documents (source id, document title, exact URL,
retrieval date, revision, fields supported, product ids). Link it from `THIRD_PARTY_LICENSES.md`,
`NOTICE` and `README.md`; `assets/SOURCES.toml` records the size and SHA-256 of
`assets/reagents/index.json` and of every bundled package.

The packages redistribute factual identifiers and independently written fields only: catalog
numbers, product names, package sizes, reported specifications and links. They contain no vendor
marketing text, manuals, images, logos or calculator code.

## Future Tm integration contract

This section documents the contract a future Tm (melting temperature) feature would use. **No Tm
calculation is implemented or changed by the reagent library**: the existing Tm algorithms, salt
corrections, primer scoring, annealing recommendations, defaults and calculated exports are
untouched, and selecting a catalog product or a buffer never changes a displayed Tm.

The contract is data-only; it describes stable identity, units, provenance, missing values, user
overrides and immutable snapshots for a future consumer.

### Tm profile (future, not yet emitted)

A future release may attach an optional `tm` object to a product variant (or to a buffer) in the
package schema, for example:

```json
{
  "profile_id": "acme:buf-1:tm-profile",
  "method": "nearest-neighbor",
  "salt_correction": "santa-lucia",
  "state": "working",
  "monovalent": {"value": 50, "unit": "mM", "basis": "1x reaction"},
  "divalent": {"value": 1.5, "unit": "mM", "basis": "1x reaction", "species": "Mg2+"},
  "dntp": {"value": 0.2, "unit": "mM", "basis": "1x reaction"},
  "primer": {"value": 0.4, "unit": "µM", "basis": "1x reaction"},
  "provenance": {"source": "s1", "locator": "Working solution table, row 2", "revision": null},
  "complete": false,
  "missing": ["dntp"]
}
```

Rules a consumer must follow:

1. **Stable identity.** `profile_id` is `<product-id>:tm-profile` (or
   `<product-id>:<variant-sku>:tm-profile`), independent of translated names and list order. It
   never changes when display text or catalog order changes.
2. **Units and basis.** Every numeric value is an object `{value, unit, basis}`. Units are
   explicit (`mM`, `µM`, `M`, `%`); `basis` distinguishes a stock from a working solution
   (`"stock"`, `"1x reaction"`, `"2x master mix"`, …). A value without a unit or basis is missing,
   not a bare number.
3. **Provenance.** `provenance` cites the package source id, the document revision (or `null`) and
   the field locator the values came from. A Tm result computed from a profile records the
   `profile_id` and the snapshot's `recorded_version`.
4. **Missing values.** A field the source does not disclose is listed in `missing` and omitted
   from the numeric fields. It is never zero, never an estimated default. A profile with
   `complete: false` is an **incomplete profile**: a consumer must recognize it as incomplete and
   refuse to substitute defaults (for example a default salt or Mg2+ value) — it may show the
   known fields and say which are missing, or ask the user to supply them as overrides.
5. **User overrides.** User-supplied values live in `Snapshot.overrides` (or My Reagents
   attributes), keyed by field name with explicit units, and are marked as user-supplied — they
   never overwrite the catalog values.
6. **Immutable snapshots.** A project snapshot freezes the catalog values it was recorded with.
   When the installed catalog later provides a Tm profile (or changes one), the snapshot only
   changes through the explicit, previewed refresh; a computed Tm in an exported document records
   the `profile_id`, the catalog version and any overrides it used.

### Example: an incomplete profile a consumer recognises without defaulting

```json
{
  "profile_id": "solis:firepol-dna-polymerase-kit:tm-profile",
  "state": "working",
  "monovalent": {"value": 50, "unit": "mM", "basis": "1x reaction"},
  "divalent": {"value": 1.5, "unit": "mM", "basis": "1x reaction", "species": "Mg2+"},
  "dntp": null,
  "primer": null,
  "provenance": {"source": "s1", "locator": "Reagents provided, 10x Reaction Buffer B", "revision": null},
  "complete": false,
  "missing": ["dntp", "primer"]
}
```

A future consumer sees `complete: false` and `missing: ["dntp", "primer"]`, so it knows the
dNTP and primer concentrations are unknown. It must not silently apply the current default Tm
formula as if the profile were complete: either it reports that the Tm cannot be computed from
this profile, or it uses values the user enters explicitly (marked as user-supplied) and records
them with the result. Until such a consumer exists, the reagent library only stores and displays
the catalog fields described above and existing Tm calculations behave exactly as before.
