# GeneCraft user manual

Installing and starting GeneCraft, the command line and keyboard shortcuts. For what the
application can do see [FEATURE.md](../FEATURE.md); for the experiment workspace workflow and the
project file format see [project-workspace.md](project-workspace.md); for building from source and
the release process see [development.md](development.md).

## Contents

- [Installing and starting](#installing-and-starting)
- [Command line](#command-line)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Where settings are kept](#where-settings-are-kept)

## Installing and starting

Prebuilt packages are attached to every [GitHub Release](../../releases): a `.deb` package for
Debian/Ubuntu, a universal `.dmg` for macOS (Apple silicon and Intel) and a `.exe` for Windows.

The desktop application opens `.dna`, GenBank, EMBL, FASTA (DNA or protein), UniProt, PIR, FASTQ
and SCF/ABI trace files directly; the workspace is
opened with **File ▸ Experiment Workspace…** or `--project <DIR>`.

## Command line

```text
genecraft [FILE]... [--screenshot <FILE.png>]

ARGS:
    FILE                      Open a .dna, GenBank, EMBL, FASTA, UniProt, PIR, FASTQ, SCF or
                              ABI (.ab1) trace file at startup (several files may be given; the
                              last one becomes active)

OPTIONS:
    --screenshot <FILE.png>   Draw the window for a moment, save a PNG screenshot and exit
    --view <NAME>             Start on a view: map, sequence, enzymes, features,
                              primers, history, gel or trace
    --dialog <NAME>           Open a dialog at startup (for example cloning, pcr, gg,
                              gibson, gateway, detect, gel, feature, primer, align, orf,
                              codon, revtrans, recipe, probe, oligo, media, featuredb, phylo, pssm, msa, props, props_protein, crispr, primerdb, online,
                              mapexport, primerdesign, order, proteintools, proteingel (sds, native),
                              blastp, blastn, swissmodel, download, uniprot, rcsb, addgene, databases, interpro, pfam, fold, mol, assemble, portal,
                              upgrade, newdoc, about, prefs, reagents; adding _run to
                              orf, fold, mol, assemble, align, gateway, phylo, pssm or upgrade performs that
                              dialog's action immediately)
    --rc                      Show the reverse complement (bottom strand) in the Sequence view
    --sel <S-E>               Select bases S..E (1-based, inclusive) at startup
    --tour [STEP]             Open the guided tour of the main window at startup (optionally at
                              a given step number)
    --lang <CODE>             Interface language: en (English), ja (日本語) or zh (简体中文)
    --theme <MODE>            Colour scheme: system (default, follows the OS), light or dark
                              (defaults for --lang and --theme come from the saved settings)
    --size <WxH>              Window size at startup (default 1440x900)
    --project <DIR>           Open the experiment workspace on the project in DIR at startup
    --ws-view <VIEW>          Workspace view to show with --project: documents (default),
                              results, review or presets
    --party                   Preview the wordmark party-popper animation (easter egg)
    --portal <DIR>            Run the team web portal without the desktop window: serve
                              the shared folder DIR over HTTP
    --port <N>                Port for --portal (default 8787)
    --check-update            Check GitHub Releases for a newer GeneCraft, print the
                              result and exit (self-upgrade; exit code 1 if offline)
    --validate-reagents [DIR] Validate the bundled reagent catalog packages (and local
                              packages in DIR, or in <config>/reagents/packages when DIR is
                              omitted), print the per-provider coverage report and exit
                              (exit code 1 when a package has diagnostics)
    --reagent-sources         Print the reagent source table (docs/reagent-sources.md) generated
                              from the bundled registry and exit
    --mcp                     Run the GeneCraft Model Context Protocol (MCP) server on
                              stdin/stdout (also `genecraft mcp`): JSON-RPC 2.0 tools for AI
                              agents to open sequence files and run the analyses and bench
                              calculators, see docs/mcp.md
    -h, --help                Show this help
    -V, --version             Show the version
```

Settings are saved in the user configuration folder and cached downloads in the user cache folder
(see [Settings and cache](../FEATURE.md#interface)): `~/.config/genecraft/settings.db` and
`~/.cache/genecraft/` on Linux, `~/Library/Application Support/GeneCraft/` and
`~/Library/Caches/GeneCraft/` on macOS, `%APPDATA%\GeneCraft\` and `%LOCALAPPDATA%\GeneCraft\cache\`
on Windows; `GENECRAFT_CONFIG_DIR` and `GENECRAFT_CACHE_DIR` override them.
`GENECRAFT_BUILTIN_DIALOG=1` makes GeneCraft always use its built-in file browser instead of the
system file dialog, and `GENECRAFT_PRIMER_DB` points the primer database at another file.

Examples:

GeneCraft ships no bundled sample files. The examples use files of the pinned biosamples
collection (`git submodule update --init --depth 1 third_party/biosamples`); the same files are
available from **Actions → Biosamples…**.

```sh
genecraft third_party/biosamples/formats/genbank/pBAD30.gb
genecraft third_party/biosamples/formats/embl/SC10H5.embl
genecraft third_party/biosamples/formats/snapgene/sample-d.dna
genecraft third_party/biosamples/formats/uniprot/P60137.txt
genecraft --view trace third_party/biosamples/formats/abi/3100.ab1
genecraft --dialog orf third_party/biosamples/formats/genbank/pBAD30.gb
genecraft --dialog mol third_party/biosamples/formats/genbank/addgene-plasmid-11664-sequence-180430.gbk
genecraft --dialog props third_party/biosamples/formats/genbank/pBAD30.gb
genecraft --dialog crispr third_party/biosamples/formats/genbank/pBAD30.gb
genecraft --dialog primerdb third_party/biosamples/formats/genbank/pBAD30.gb
genecraft --dialog primerdesign third_party/biosamples/formats/genbank/pBAD30.gb
genecraft --dialog order third_party/biosamples/formats/genbank/pBAD30.gb
genecraft --dialog proteintools third_party/biosamples/formats/genbank/pBAD30.gb
genecraft --dialog proteingel third_party/biosamples/formats/genbank/pBAD30.gb
genecraft --dialog revtrans third_party/biosamples/formats/genbank/pBAD30.gb
genecraft --dialog recipe third_party/biosamples/formats/genbank/pBAD30.gb
genecraft --dialog probe third_party/biosamples/formats/genbank/pBAD30.gb
genecraft --dialog oligo third_party/biosamples/formats/genbank/pBAD30.gb
genecraft --dialog media
genecraft --dialog featuredb
genecraft --lang ja --dialog gibson vector.gb insert.fasta
genecraft --dialog assemble_run read_fwd.scf read_rev.scf
genecraft --dialog gateway_run donor.gb attB_pcr.gb
genecraft --tour --dialog prefs
genecraft --lang zh third_party/biosamples/formats/genbank/pBAD30.gb
genecraft --portal ./shared_dna --port 8787
genecraft --check-update
```

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+N` | New DNA or RNA file |
| `Ctrl+O` | Open file |
| `Ctrl+S` | Save |
| `Ctrl+W` / `⌘W` | Close the active tab (asks before discarding unsaved changes) |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo |
| `Ctrl+C` / `Ctrl+V` | Copy selected bases / paste bases at the selection |
| `Ctrl+F` | Find DNA sequence |
| `F3` / `Shift+F3` | Find next / previous match |
| `Ctrl+1` … `Ctrl+6` | Switch view: Map, Sequence, Enzymes, Features, Primers, History |
| `Ctrl+A` | Select all bases |
| `Ctrl++` / `Ctrl+-` | Zoom in / out |

## File associations

**Edit → Preferences → File associations** registers GeneCraft with the operating system as the
default application for the sequence files it opens. Each format is one checkbox: ticking it
registers GeneCraft for that format straight away, unticking it removes the registration for that
format again (unticking the last registered format removes the registration files). No other
program's settings are changed and no administrator rights are needed.

| Format group | Extensions |
| --- | --- |
| GeneCraft DNA | `.dna` |
| GenBank | `.gb`, `.gbk`, `.gbff`, `.genbank` |
| FASTA | `.fa`, `.fasta`, `.fna`, `.faa`, `.ffn`, `.fas`, `.fst`, `.fsa` |
| EMBL | `.embl`, `.imgt` |
| PIR | `.pir` |
| FASTQ | `.fastq`, `.fq` |
| Sequencing traces | `.ab1`, `.scf` |

`.txt` files are never claimed (GeneCraft can read plain sequence text, but claiming every text
file would be wrong). What "registered" means on each system:

| OS | What is written |
| --- | --- |
| Linux | `$XDG_DATA_HOME/mime/packages/genecraft.xml` (MIME types and globs), `$XDG_DATA_HOME/applications/genecraft.desktop` and the default entries in `$XDG_CONFIG_HOME/mimeapps.list`; previous handlers stay listed as fallbacks |
| macOS | `CFBundleDocumentTypes` in the running `GeneCraft.app`'s `Info.plist`, followed by a LaunchServices re-registration |
| Windows | per-user `HKCU\Software\Classes\GeneCraft.*` program ids, `HKCU\Software\GeneCraft\Capabilities` and the `RegisteredApplications` list |

The checkboxes show the state read back from the operating system. The line under the list says
how many formats are registered and which file holds the registration. If the system refuses the
change (for example a read-only location or an application bundle that cannot be edited), the
error is shown under the list and the checkbox returns to the real state.

## Where settings are kept

Preferences, the window layout choices and the recent-project list are stored per user (see
[Interface](../FEATURE.md#interface) for what is remembered). `GENECRAFT_CONFIG_DIR` and
`GENECRAFT_CACHE_DIR` override the locations below.

| OS | Settings | Cache (downloaded updates) |
| --- | --- | --- |
| Linux | `$XDG_CONFIG_HOME/genecraft/settings.db` (default `~/.config/genecraft/`) | `$XDG_CACHE_HOME/genecraft/` (default `~/.cache/genecraft/`) |
| macOS | `~/Library/Application Support/GeneCraft/settings.db` | `~/Library/Caches/GeneCraft/` |
| Windows | `%APPDATA%\GeneCraft\settings.db` | `%LOCALAPPDATA%\GeneCraft\cache\` |

The primer database lives next to the settings in `primers.tsv` unless `GENECRAFT_PRIMER_DB`
names another file. Experiment workspace projects are self-contained folders (see
[project-workspace.md](project-workspace.md)); recent project folders are remembered in the
settings file.
