# TODO — Reagent library and independent manufacturer catalogs

> Temporary campaign checklist for this draft PR. Track progress here while implementing. Move durable contracts and instructions into the owning docs and remove this file before final review.

## Execution mandate — continue until mergeable

The maintainer authorizes the implementing agent to research public manufacturer sources, choose representative products, design the schema and UI, implement, test, push incremental commits to this PR branch and resolve review feedback without intermediate sign-off. Progress comments are asynchronous updates. Continue immediately after posting them. Do not pause at a plan, prototype, first provider, data-only commit, green seed CI or review checkpoint.

- [ ] Keep working in this PR through the complete acceptance checklist. Decide routine engineering tradeoffs independently and document important decisions. Preserve concurrent changes. Refresh main and resolve conflicts without force-pushing.
- [ ] If an individual page is inaccessible, try the manufacturer's regional sites, official product manuals, technical data sheets or other documented products. Continue with other records and implementation in parallel with unresolved research. Record persistent gaps honestly. Escalate only when all remaining work genuinely requires external access or a mandatory independent decision.
- [ ] Finish at **READY_TO_MERGE**. Remove the temporary checklist, review the final diff, mark the PR ready, check the latest head against current main, fix failures and actionable review findings, and verify required checks and repository merge requirements. Report the head SHA, evidence and merge status. If an external requirement remains, state it explicitly and do not claim readiness. Do not merge, force-push, bypass protections, tag or publish.

## 1. Product goal

A researcher can browse enzymes, buffers, master mixes and kits by manufacturer, keep a personal list of products actually used in the lab, and reopen a project with the same reagent information even after a catalog changes. All routine browsing, search and editing work offline.

Read CONTRIBUTING.md and the workspace documentation first. Inspect the current settings, preferences, workspace persistence and export paths. Keep standalone document workflows intact. This campaign owns reagent data and the user experience around it. An independent Tm implementation is in progress outside this branch.

## 2. Initial manufacturer coverage

These are coverage groups for planning. They do not define legal domicile or restrict availability by user location. Links are discovery starting points. Every shipped record needs its own authoritative source.

| Coverage | Stable provider ID | Manufacturer or catalog | Fresh install |
|---|---|---|---|
| North America | `neb` | [New England Biolabs (NEB)](https://neb.com/) | On |
| North America | `thermo-fisher` | [Thermo Fisher Scientific](https://thermofisher.com/) | On |
| North America | `promega` | [Promega](https://promega.com/) | Off |
| North America | `bio-rad` | [Bio-Rad](https://bio-rad.com/) | Off |
| North America | `zymo` | [Zymo Research](https://zymoresearch.com/) | Off |
| North America | `idt` | [Integrated DNA Technologies (IDT)](https://idtdna.com/) | Off |
| Europe | `qiagen` | [QIAGEN](https://qiagen.com/) | Off |
| Europe | `roche` | [Roche Life Science](https://lifescience.roche.com/) | Off |
| Europe | `merck` | [Merck / Sigma-Aldrich](https://sigmaaldrich.com/) | Off |
| Europe | `jena-bioscience` | [Jena Bioscience](https://jenabioscience.com/) | Off |
| Europe | `solis` | [Solis BioDyne](https://solisbiodyne.com/) | Off |
| Europe | `eurx` | [EURx](https://eurx.com.pl/) | Off |
| Asia-Pacific | `takara` | [Takara Bio](https://takarabio.com/) | On |
| Asia-Pacific | `vazyme` | [Vazyme](https://vazyme.com/) | Off |
| Asia-Pacific | `transgen` | [TransGen Biotech](https://transgenbiotech.com/) | Off |
| Asia-Pacific | `toyo` | [TOYOBO](https://toyobo-global.com/) | Off |
| Asia-Pacific | `yeasen` | [Yeasen Biotechnology](https://yeasen.com/) | Off |
| Asia-Pacific | `bioneer` | [Bioneer](https://bioneer.com/) | Off |

- [ ] Ship all 18 independently selectable catalogs, including the 15 disabled by default. Curate multiple distinct, verified products per manufacturer with catalog numbers and product-specific sources. Prioritize breadth across relevant product families, especially for the three defaults. Package sizes, aliases and regional listings of the same product count once. Empty manifests, homepage links alone and synthetic products do not count as coverage.
- [ ] Cover enzymes, buffers, master mixes and multi-component kits across the initial collection. Prioritize useful depth for the three defaults. Include at least one documented product–buffer association and one kit with individually addressable components. Show the actual scope of coverage without implying a complete vendor catalog.
- [ ] Normalize manufacturer names, regional storefronts, aliases and sub-brands. Search for NEB, ThermoFisher, Thermo Scientific, Invitrogen and Takara Bio should resolve to the appropriate enabled providers. Keep a product's brand visible. Do not duplicate a product or create extra default switches for a regional alias.
- [ ] If a source cannot be verified, record the gap, seek another official record from the same vendor and do not invent values or silently drop the vendor.

### Live source collection

- [ ] Open and read actual public manufacturer product pages and official technical documents for all 18 providers during this campaign. Use the vendor links above for discovery. Do not rely on search snippets, model memory, reseller listings or fabricated URLs as evidence. Respect access controls and redistribution terms.
- [ ] For each product verify identity, catalog number, product family and every populated technical field against the underlying source. Capture the canonical URL, document title, retrieval date, revision when available and a field-level locator such as section, table or PDF page. Distinguish kit components from separately orderable items. Where sources disagree, preserve the conflict and omit unsupported values.
- [ ] Provide a repeatable local validation command and a coverage report by provider and category. Count distinct verified products, source documents, missing fields and unresolved discrepancies. Check identifiers, source references, units and duplicates offline. Record live source checks separately so routine CI does not depend on vendor websites.
- [ ] Before handoff, reopen a representative product source for each manufacturer and cross-check the shipped data against it. Include the results in the PR. Resolve discrepancies across related records and repeat affected checks.

## 3. Data plugins

- [ ] Use one versioned, data-only package per manufacturer under `assets/reagents/<provider-id>/`. Define a documented manifest, product records and source references. Discover bundled packages through a generated index or equivalent. Adding a provider should require data, attribution and validation only, with no new Rust match arms or UI branches.
- [ ] Support optional local packages in the user configuration directory through the same schema. No executable extensions, startup downloads or background vendor requests. Validate before activation. Reject unsupported versions, duplicate IDs, broken component references and conflicting package identities with actionable per-package diagnostics. A broken provider must not prevent startup or disable unrelated providers.
- [ ] Separate provider, product, formulation revision, kit membership and personal records. Use stable namespaced identifiers independent of translated names or list order. Preserve SKU, package variants, aliases, revision and retired status. Keep vendor SKUs separate from the existing enzyme recognition database.
- [ ] Store reported values with units, concentration basis, source and revision. Distinguish stock from working solution and undisclosed from zero, estimated and user-supplied. A bundle can include a named buffer with an undisclosed formulation. Never infer an undisclosed composition from product branding.
- [ ] Include a small synthetic test package outside the production registry. Demonstrate adding, disabling, updating and removing it without changes to application code.

## 4. Preferences and personal library

- [ ] Add **Edit → Preferences → Reagents** in `src/ui/prefs_dialog.rs`, persisted through `src/settings.rs`. Show all installed providers with search, independent toggles, catalog version, entry count, diagnostics and source links. Provide a reset-to-defaults action scoped to provider selection.
- [ ] Fresh installs and upgrades with no saved preference enable exactly `neb`, `thermo-fisher` and `takara`. Explicitly disabling every provider must survive restart. Newly installed providers start disabled. Persist choices by stable ID. Never silently re-enable a disabled provider during updates.
- [ ] Add **Tools → Reagent Library** or the equivalent existing Actions entry. Group by manufacturer, filter by category and search enabled records by name, alias and SKU. Show product details, linked components, source, revision and missing information. Apply preference changes immediately to search, favorites and new selections.
- [ ] Keep **My Reagents** available independently of vendor switches. Allow users to create a custom manufacturer or product, duplicate a vendor record into an editable personal copy, edit, favorite, remove and export/import personal entries. Preserve source lineage on copies. Updates must never overwrite user edits. Keep storage local and atomic, with visible failures and retry.
- [ ] Persist a project snapshot of each referenced product, formulation revision, source and user overrides. Disabling, removing or upgrading a provider must leave historical snapshots readable. Clearly distinguish the recorded revision from the installed one. Refresh only on explicit action, with a preview of changes.
- [ ] Cover English, Simplified Chinese and Japanese, keyboard navigation, narrow windows and the empty state with all providers disabled.

## 5. Third-party attribution is part of the deliverable

- [ ] Publish `docs/reagent-sources.md` grouped by manufacturer. Include product IDs, exact official product page or datasheet links, document revision or retrieval date, fields supported, redistribution basis, limitations and any independent normalization. Link the document from README and THIRD_PARTY_LICENSES.md. Maintain NOTICE and `assets/SOURCES.toml` as required by repository policy.
- [ ] Record stable source IDs in the packages so the detail view and documentation refer to the same evidence. Prefer generating the source table from the registry. Validate that every shipped record resolves to a source and every package file has a matching checksum. Include the notices and attribution index in distributed builds.
- [ ] Use independently curated factual fields and original descriptions. Public availability alone does not establish redistribution permission. Do not bundle proprietary catalogs, manuals, logos, copied marketing text or calculator implementations. Where redistribution is unclear, limit the entry to permitted identifiers and links and mark the missing data.

## 6. Tm coordination boundary

- [ ] Document a future integration contract in `docs/reagent-library.md` covering stable profile identity, units and basis, provenance, missing values, user overrides and immutable snapshots. Provide an example of an incomplete profile that a future consumer can recognize without substituting defaults.
- [ ] Leave Tm algorithms, salt corrections, primer scoring, annealing recommendations, existing defaults and calculated exports unchanged. Do not create a second calculation engine, guess the unpushed API or block this campaign waiting for it. Catalog selection alone must never change a displayed Tm.
- [ ] If the parallel implementation lands during this PR, refresh main and preserve it. Record the actual integration point and remaining work for a separate follow-up. No live Tm integration is required here.

## 7. Verification and handoff

- [ ] Test all 18 packages and the exact three-provider default set. Test migration, explicit empty selection, reset, restart, alias search, cross-vendor SKU collisions, invalid packages and a newly installed provider.
- [ ] Exercise an offline end-to-end flow. Enable a European provider, copy a product into My Reagents, edit it, reference it in a project, disable the provider, restart and reopen. Confirm the source is absent from new searches, the personal copy remains editable and the historical snapshot is unchanged. Repeat with a catalog upgrade and a failed personal-library write.
- [ ] Run `cargo test --locked`, source/manifest validation and the existing calculation regressions. Provide PR evidence for preferences, product details, personal editing and a reopened snapshot. Keep screenshots and build outputs out of Git.
- [ ] Report actual per-provider coverage and source gaps, tested commit, commands and results. Update durable documentation and remove temporary campaign files before final review. Continue through the READY_TO_MERGE checks above.
