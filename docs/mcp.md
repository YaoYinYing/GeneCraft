# MCP server: driving GeneCraft from AI agents

GeneCraft can run as a [Model Context Protocol](https://modelcontextprotocol.io) (MCP) server, so
an AI agent can open sequence files and call GeneCraft's analyses and bench calculators directly.
The server uses the standard MCP stdio transport: JSON-RPC 2.0 messages, one per line, on stdin
and stdout. It never opens a window and needs no display.

- [Starting the server](#starting-the-server)
- [Connecting an MCP client](#connecting-an-mcp-client)
- [Protocol](#protocol)
- [Documents](#documents)
- [Tools](#tools)
- [Output format](#output-format)
- [Example session](#example-session)
- [Notes and limits](#notes-and-limits)

## Starting the server

```sh
genecraft --mcp
# or, equivalently
genecraft mcp
```

The server reads requests from stdin until the client closes it, then exits with code 0. Errors
are written to stderr as `genecraft mcp: ...` and exit with code 1. The binary is the same
desktop application; no separate download is needed.

## Connecting an MCP client

Any MCP client that starts stdio servers works. The usual `mcpServers` entry (Claude Desktop,
Claude Code `--mcp-config`, and similar clients) is:

```json
{
  "mcpServers": {
    "genecraft": { "command": "genecraft", "args": ["--mcp"] }
  }
}
```

With Claude Code on the command line: `claude mcp add genecraft -- genecraft --mcp`. Use the
absolute path of the `genecraft` executable as `command` when it is not on the client's `PATH`.

## Protocol

| Method | Answer |
| --- | --- |
| `initialize` | `protocolVersion` (the client's when it is one of `2025-06-18`, `2025-03-26`, `2024-11-05`, otherwise `2025-06-18`), `capabilities.tools`, `serverInfo` (`name` `genecraft`, `version`) and a short `instructions` text |
| `ping` | `{}` |
| `tools/list` | the 18 tools with JSON input schemas |
| `tools/call` | `{content:[{type:"text", text}], isError}` |

Notifications (messages without an `id`, such as `notifications/initialized` or
`notifications/cancelled`) are accepted and get no reply. Blank lines are ignored.

JSON-RPC errors are used for protocol problems only: `-32700` parse error, `-32601` unknown
method, `-32602` unknown tool name or missing arguments. A tool that ran but could not do its job
(PCR with primers that do not bind, an unknown enzyme, a missing file, a document range out of
bounds) answers normally with `isError: true` and a text that says why; the message is the same
one the dialog would show.

## Documents

`open_file` loads a file the same way **File ▸ Open** does — SnapGene `.dna`, GenBank, EMBL,
FASTA (DNA), FASTQ, SCF/ABI traces and plain sequence text — and keeps it in memory for the
lifetime of the server process. Each opened file gets a number (1, 2, …). Every document tool
takes an optional `doc` argument: a number, a document name or a file name; when it is omitted
the most recently opened document is used. Nothing is written back to disk, so the files on your
disk are never modified by the server.

## Tools

Document tools (the `doc` argument is optional for all of them):

| Tool | Arguments | Result |
| --- | --- | --- |
| `open_file` | `path` | opens the file as document N and prints its name, length, topology, feature and primer counts |
| `list_documents` | — | one line per open document (number, name, length, topology, features, primers; `[active]` marks the most recent) |
| `close_document` | `doc` | closes a document and frees its number |
| `get_sequence` | `start`, `end` | the DNA sequence, or a 1-based inclusive range; ranges wrap around a circular molecule |
| `get_features` | — | one line per annotated feature |
| `get_primers` | — | one line per annotated primer |
| `detect_common_features` | `threshold` (0–1, default 0.9) | features found by DNA match in the built-in part library and in your own Common Feature Database |
| `find_orfs` | `min_aa` (50), `require_start` (true), `include_reverse` (true) | open reading frames on the forward and reverse strand |
| `restriction_sites` | `enzyme` | recognition sequence, cut positions and cut counts for one restriction enzyme |
| `pcr` | `forward`, `reverse`, `include_product` (false) | product length, template region, primer Tm / anneal / tail lengths, optional product sequence |

Bench calculators (they work without any document, and do not depend on the desktop window):

| Tool | Arguments | Result |
| --- | --- | --- |
| `primer_tm` | `sequence`, `model` (santalucia), `na_mm` (50), `primer_nm` (250) | Tm, length, GC content, model and conditions; models: `santalucia`, `santalucia_ln`, `breslauer86`, `gc`, `wallace` |
| `reverse_translate` | `protein`, `table` (ecoli) | back-translated DNA, GC %, codon table (`ecoli`, `human`, `yeast`) and notes |
| `pcr_master_mix` | `volume_ul` (25), `reactions` (1), `overage_pct` (10) | per-reaction and total volumes for buffer, dNTPs, primers, polymerase and water, plus the separate template DNA |
| `ligation_setup` | `vector_bp`, `insert_bp`, `vector_ng` (50), `ratio` (3), `vector_stock` (50), `insert_stock` (50), `reaction_ul` (20) | pmol and ng of vector and insert for the molar ratio, µL of DNA, buffer, ligase and water, dilution hints and an overfill warning |
| `agarose_gel` | `min_bp`, `max_bp`, `gel_ml` (50), `buffer` (tae), `electrode_cm` (20) | agarose percentage and grams, buffer stock and water, ethidium bromide, loading buffer, running voltage range and warnings; buffers: `tae`, `tbe`, `tpe` |
| `oligo_calculator` | `sequence`, `nmol` (25), `target_um` (100) | length, GC content, molecular mass, pmol per µg, mass of the amount and resuspension volume |
| `probe_tm` | `sequence`, `model` (baldino), `na_m` (0.5), `mismatch_pct` (0) | probe Tm, hybridization range and wash temperature, warnings; models: `baldino`, `guessmer`, `wallace` |
| `medium_recipe` | `medium`, `volume_ml` (1000), `agar` (none) | scaled ingredients for LB, 2×YT, SOB, SOC, Terrific Broth, NZCYM, NZYM, NZM, M9 or GYT; `agar`: `none`, `plates` or `top` |

Numbers may be given as JSON numbers or as numeric strings, booleans as `true`/`false` or
`"true"`/`"1"`. Every tool description and argument schema is also available from `tools/list`.

## Output format

Each tool result is one text block:

- **Tables** are tab-separated with a header row, one record per line, numbers formatted the way
  the desktop dialogs format them (thousands separators, °C, µL, ng).
- `get_features`: `name`, `type`, `start`, `end`, `strand` (`+`, `-`, `both` or `.`), `length`
  (`N bp`). A `↻` after `end` marks a feature that wraps the origin of a circular molecule;
  `start` and `end` are 1-based.
- `detect_common_features`: `name`, `type`, `start`, `end`, `strand`, `identity` (a percentage
  such as `100.0%`); wrapping coordinates are marked with `↻` here too.
- `find_orfs`: `start`, `end`, `strand` (`+` or `-`), `frame`, `length` (`N aa`), `protein`
  (one-letter sequence).
- `get_primers`: `name`, `sequence`, `length` (`N nt`), `Tm (C)`, `bindings` — binding sites as
  `start..end(+)` when the primer matches the top strand (forward) and `start..end(-)` when it
  anneals to the top strand (reverse), or `-` when there are none.
- `restriction_sites`: a header line with the enzyme's recognition sequence and number of cuts,
  then one line per site with the 1-based site position, the top- and bottom-strand cut
  coordinates (top-strand basis, 0-based) and which strand the site was found on.

Failures set `isError: true`; the text is a plain explanation (for PCR: `PCR failed:` followed by
one bullet per problem, exactly as in the dialog).

## Example session

```text
→ {"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"agent","version":"1"}}}
← {"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05","capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"genecraft","version":"1.16.0"},"instructions":"GeneCraft DNA analysis and cloning workbench. …"}}
→ {"jsonrpc":"2.0","method":"notifications/initialized"}
→ {"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"open_file","arguments":{"path":"pBAD30.gb"}}}
← {"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"Opened document 1: pBAD30 — 4,923 bp, circular, 13 features, 0 primers"}],"isError":false}}
→ {"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"detect_common_features","arguments":{}}}
← {"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"name\ttype\tstart\tend\tstrand\tidentity\n…"}],"isError":false}}
→ {"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"agarose_gel","arguments":{"min_bp":500,"max_bp":3000}}}
← {"jsonrpc":"2.0","id":4,"result":{"content":[{"type":"text","text":"Agarose gel — fragments 500–3,000 bp, 50 mL gel, TAE (1×)\nAgarose powder: 0.45 g (0.9 %, resolves 500–7,000 bp)\n50× TAE stock: 1 mL, diluted to 50 mL with water (water 49 mL)\n…"}],"isError":false}}
```

A quick manual check on Linux or macOS:

```sh
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"primer_tm","arguments":{"sequence":"ACGTACGTACGTACGTACGT"}}}' \
  | genecraft --mcp
```

## Notes and limits

- Documents live in memory for the server session; close and reopen the server process to pick up
  a changed file. Re-opening the same path makes a second document.
- `detect_common_features` re-reads your `my_common_features.json` (Common Feature Database) on
  every call, so entries added in the app are seen by a running server.
- The default Tm model for `get_primers` comes from the Tm model saved in Settings → Primer Tm
  (`santalucia` when nothing is saved). Pass `model` to `primer_tm` to choose one explicitly.
- Tools that need the network (BLAST, SWISS-MODEL, downloads, the upgrade check) and the
  interactive dialogs (assemblies, primer design, reports) are not MCP tools; they stay in the
  desktop application.
- The server is stateless between processes: no settings are changed and no project is written.
