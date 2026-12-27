//! Metadata sheets: read CSV/XLSX, preview a keyed import (duplicate keys, unmatched rows,
//! conversion errors, pending overwrites) and export a metadata table. Applying a plan is one
//! recoverable operation on the project (a single save and a single undo step).

use crate::workspace::{ItemResult, Project, WsError};
use std::path::Path;

/// A sheet as text cells: the header row and the data rows.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Sheet {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// RFC 4180 style CSV: quoted fields, doubled quotes inside quotes, CRLF or LF line ends, a
/// leading byte-order mark; blank lines are skipped.
pub fn parse_csv(text: &str) -> Sheet {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut any = false;
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if in_quotes {
            if c == '"' {
                if it.peek() == Some(&'"') {
                    it.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(c);
            }
            continue;
        }
        match c {
            '"' if cur.is_empty() => {
                in_quotes = true;
                any = true;
            }
            ',' => {
                row.push(std::mem::take(&mut cur));
                any = true;
            }
            '\r' => {}
            '\n' => {
                if any || !cur.is_empty() || !row.is_empty() {
                    row.push(std::mem::take(&mut cur));
                    rows.push(std::mem::take(&mut row));
                }
                cur.clear();
                any = false;
            }
            other => {
                cur.push(other);
                any = true;
            }
        }
    }
    if any || !cur.is_empty() || !row.is_empty() {
        row.push(cur);
        rows.push(row);
    }
    let mut it = rows.into_iter();
    let headers: Vec<String> = it.next().unwrap_or_default().into_iter().map(|h| h.trim().to_string()).collect();
    let rows: Vec<Vec<String>> = it.map(|r| r.into_iter().map(|c| c.trim().to_string()).collect()).collect();
    Sheet { headers, rows }
}

/// Read a metadata sheet from a file: `.xlsx` workbooks (first worksheet) or CSV text.
pub fn read_sheet(path: &Path) -> Result<Sheet, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {}", path.display(), e))?;
    let is_xlsx = path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("xlsx")).unwrap_or(false) || bytes.starts_with(b"PK");
    if is_xlsx {
        let texts = crate::xlsx::sheet_texts(&bytes)?;
        let mut it = texts.into_iter();
        let headers: Vec<String> = it.next().unwrap_or_default().into_iter().map(|h| h.trim().to_string()).collect();
        let rows: Vec<Vec<String>> = it.map(|r| r.into_iter().map(|c| c.trim().to_string()).collect()).collect();
        Ok(Sheet { headers, rows })
    } else {
        Ok(parse_csv(&String::from_utf8_lossy(&bytes)))
    }
}

/// Default column mapping: a column whose header equals a project field key (case-insensitive) is
/// mapped to that field.
pub fn default_mapping(project: &Project, sheet: &Sheet) -> Vec<Option<String>> {
    sheet
        .headers
        .iter()
        .map(|h| {
            let h = h.trim().to_lowercase();
            project.fields.iter().find(|f| f.key.to_lowercase() == h).map(|f| f.key.clone())
        })
        .collect()
}

/// How one sheet row will be applied.
#[derive(Clone, Debug, PartialEq)]
pub enum RowOutcome {
    /// The document matched; `changes` are the values to set, `overwrites` lists fields whose
    /// current non-empty value would be replaced (field, old value).
    Ready { doc_id: String, changes: Vec<(String, Option<String>)>, overwrites: Vec<(String, Option<String>)> },
    /// The key appears more than once in the sheet (also first seen at that 0-based data row).
    DuplicateKey { first_row: usize },
    /// No project document matches the key.
    Unmatched,
    /// Several project documents match the key (same name): import by id to disambiguate.
    Ambiguous(Vec<String>),
    /// A cell does not fit the kind of its field.
    ConversionError { column: String, value: String, message: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanRow {
    /// 0-based data row in the sheet.
    pub row: usize,
    pub key: String,
    pub outcome: RowOutcome,
}

/// Preview of a keyed metadata import. Nothing has been changed yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub key_column: usize,
    /// Field key for every sheet column (`None` = ignored).
    pub mapping: Vec<Option<String>>,
    pub rows: Vec<PlanRow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct PlanCounts {
    pub ready: usize,
    pub overwrites: usize,
    pub duplicates: usize,
    pub unmatched: usize,
    pub ambiguous: usize,
    pub errors: usize,
}

impl Plan {
    pub fn counts(&self) -> PlanCounts {
        let mut c = PlanCounts::default();
        for r in &self.rows {
            match &r.outcome {
                RowOutcome::Ready { overwrites, .. } => {
                    c.ready += 1;
                    c.overwrites += overwrites.len();
                }
                RowOutcome::DuplicateKey { .. } => c.duplicates += 1,
                RowOutcome::Unmatched => c.unmatched += 1,
                RowOutcome::Ambiguous(_) => c.ambiguous += 1,
                RowOutcome::ConversionError { .. } => c.errors += 1,
            }
        }
        c
    }

    /// Apply every ready row as one recoverable operation (one save, one undo step). Returns one
    /// item result per cell change, in row order.
    pub fn apply(&self, project: &mut Project) -> Result<Vec<ItemResult>, WsError> {
        let mut changes: Vec<(String, String, Option<String>)> = Vec::new();
        for r in &self.rows {
            if let RowOutcome::Ready { doc_id, changes: ch, .. } = &r.outcome {
                for (k, v) in ch {
                    changes.push((doc_id.clone(), k.clone(), v.clone()));
                }
            }
        }
        project.set_meta_batch(&changes)
    }
}

/// Documents whose id, name, file stem or display label equal `key`.
fn match_key(project: &Project, key: &str) -> Vec<String> {
    let mut hits: Vec<String> = Vec::new();
    for d in &project.docs {
        let stem = Path::new(&d.name).file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let hit = d.id == key
            || d.name == key
            || (!stem.is_empty() && stem == key)
            || project.display_label(&d.id) == key
            || d.imported_from.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy() == key).unwrap_or(false);
        if hit {
            hits.push(d.id.clone());
        }
    }
    hits
}

/// Build the preview of a keyed import: `key_column` picks the sheet column that identifies the
/// document; `mapping[i]` names the project field that column `i` fills.
pub fn plan(project: &Project, sheet: &Sheet, key_column: usize, mapping: &[Option<String>]) -> Result<Plan, String> {
    if key_column >= sheet.headers.len() {
        return Err("the key column is outside the sheet".to_string());
    }
    if mapping.len() != sheet.headers.len() {
        return Err("the column mapping does not match the sheet".to_string());
    }
    for f in mapping.iter().flatten() {
        if !project.fields.iter().any(|x| &x.key == f) {
            return Err(format!("unknown field {:?}", f));
        }
    }
    // first occurrence of every key in the sheet
    let mut first: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut dup: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (i, row) in sheet.rows.iter().enumerate() {
        let key = row.get(key_column).map(|s| s.trim().to_string()).unwrap_or_default();
        if key.is_empty() {
            continue;
        }
        if first.contains_key(&key) {
            dup.insert(key);
        } else {
            first.insert(key, i);
        }
    }
    let mut rows = Vec::new();
    // first row that claimed each document: a second row resolving to the same document is a
    // duplicate as well (for example `a.fasta` and `a`)
    let mut claimed: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (i, row) in sheet.rows.iter().enumerate() {
        let key = row.get(key_column).map(|s| s.trim().to_string()).unwrap_or_default();
        let outcome = if key.is_empty() {
            RowOutcome::Unmatched
        } else if dup.contains(&key) {
            RowOutcome::DuplicateKey { first_row: first[&key] }
        } else {
            let hits = match_key(project, &key);
            match hits.len() {
                0 => RowOutcome::Unmatched,
                n if n > 1 => RowOutcome::Ambiguous(hits),
                _ => {
                    let doc_id = hits[0].clone();
                    let doc = project.doc(&doc_id).unwrap();
                    let mut changes: Vec<(String, Option<String>)> = Vec::new();
                    let mut overwrites: Vec<(String, Option<String>)> = Vec::new();
                    let mut error: Option<RowOutcome> = None;
                    for (col, field) in mapping.iter().enumerate() {
                        let Some(field) = field else { continue };
                        let raw = row.get(col).cloned().unwrap_or_default();
                        if raw.trim().is_empty() {
                            continue; // a blank cell leaves the value as it is
                        }
                        match project.check_value(field, Some(&raw)) {
                            Err(e) => {
                                error = Some(RowOutcome::ConversionError { column: sheet.headers.get(col).cloned().unwrap_or_default(), value: raw, message: e.to_string() });
                                break;
                            }
                            Ok(Some(v)) => {
                                let cur = doc.metadata.get(field);
                                if cur.map(|c| c != &v).unwrap_or(true) {
                                    if let Some(old) = cur {
                                        overwrites.push((field.clone(), Some(old.clone())));
                                    }
                                    changes.push((field.clone(), Some(v)));
                                }
                            }
                            Ok(None) => {}
                        }
                    }
                    let outcome = error.unwrap_or(RowOutcome::Ready { doc_id: doc_id.clone(), changes, overwrites });
                    match outcome {
                        RowOutcome::Ready { .. } => match claimed.get(&doc_id) {
                            Some(&first_row) => RowOutcome::DuplicateKey { first_row },
                            None => {
                                claimed.insert(doc_id, i);
                                outcome
                            }
                        },
                        other => other,
                    }
                }
            }
        };
        rows.push(PlanRow { row: i, key, outcome });
    }
    Ok(Plan { key_column, mapping: mapping.to_vec(), rows })
}

fn csv_cell(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Metadata table of the given documents as CSV (one column per project field; missing values
/// are empty cells, zero is written as `0`; number columns carry their unit in the header).
pub fn export_csv(project: &Project, ids: &[String]) -> String {
    let mut headers: Vec<String> = vec!["id".into(), "name".into(), "kind".into(), "folder".into(), "revision".into(), "review".into(), "updated".into()];
    for f in &project.fields {
        headers.push(if f.unit.is_empty() { f.key.clone() } else { format!("{} ({})", f.key, f.unit) });
    }
    let mut out = String::new();
    out.push_str(&headers.iter().map(|h| csv_cell(h)).collect::<Vec<_>>().join(","));
    out.push('\n');
    for id in ids {
        let Some(d) = project.doc(id) else { continue };
        let mut cells: Vec<String> = vec![
            d.id.clone(),
            project.display_label(&d.id),
            d.kind.as_str().to_string(),
            d.folder.clone().unwrap_or_default(),
            d.revision.to_string(),
            d.review.as_str().to_string(),
            d.updated.to_string(),
        ];
        for f in &project.fields {
            cells.push(d.metadata.get(&f.key).cloned().unwrap_or_default());
        }
        out.push_str(&cells.iter().map(|c| csv_cell(c)).collect::<Vec<_>>().join(","));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::{DocKind, FieldKind, StorageChoice};
    use std::fs;

    struct Tmp(std::path::PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn tmp(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("genecraft-meta-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }

    #[test]
    fn csv_parser_handles_quotes_commas_and_line_ends() {
        let s = parse_csv("\u{feff}sample, concentration ,note\r\nS1,\"1,5\",\"say \"\"hi\"\"\"\r\n\r\nS2,0,plain\n");
        assert_eq!(s.headers, vec!["sample", "concentration", "note"]);
        assert_eq!(s.rows, vec![vec!["S1", "1,5", "say \"hi\""], vec!["S2", "0", "plain"]]);
        let empty = parse_csv("");
        assert!(empty.headers.is_empty() && empty.rows.is_empty());
        // multi-line quoted cells stay one cell
        let m = parse_csv("a,b\n\"line1\nline2\",x\n");
        assert_eq!(m.rows, vec![vec!["line1\nline2", "x"]]);
    }

    fn setup(tag: &str) -> (Tmp, Project, Vec<String>) {
        let t = tmp(tag);
        let mut ids = Vec::new();
        for n in ["a.fasta", "b.fasta", "c.fasta", "d.fasta"] {
            let p = t.0.join("in").join(n);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, format!(">{}\nATGAAATAA\n", n)).unwrap();
            ids.push(p);
        }
        let mut p = Project::create(&t.0.join("proj"), "Meta").unwrap();
        p.add_field("sample", FieldKind::Text, "", &[]).unwrap();
        p.add_field("conc", FieldKind::Number, "ng/µL", &[]).unwrap();
        p.add_field("run", FieldKind::Category, "", &["R1", "R2"]).unwrap();
        let mut out = Vec::new();
        for src in &ids {
            out.push(p.import(src, StorageChoice::Linked, None).unwrap().id);
        }
        p.set_meta(&out[1], "conc", Some("7")).unwrap();
        (t, p, out)
    }

    #[test]
    fn keyed_import_previews_duplicates_unmatched_conversion_errors_and_overwrites() {
        let (_t, mut p, ids) = setup("plan");
        let sheet = parse_csv("sample,conc,run,unknown\nS-1,0,R1,x\nS-2,fast,R2,y\nS-3,4,R9,z\nmiss,1,R1,\nS-1,2,R1,\nb.fasta,9,R2,\n");
        assert_eq!(default_mapping(&p, &sheet), vec![Some("sample".to_string()), Some("conc".to_string()), Some("run".to_string()), None]);
        let mapping = default_mapping(&p, &sheet);
        // key by the "sample" column does not match document names: everything is unmatched
        let by_meta = plan(&p, &sheet, 0, &mapping).unwrap();
        let cm = by_meta.counts();
        assert_eq!((cm.unmatched, cm.duplicates, cm.ready), (3, 2, 1), "by meta value: 3 unmatched, a duplicated key, one doc matched by its file name");
        assert_eq!(by_meta.rows.iter().filter(|r| matches!(r.outcome, RowOutcome::Ready { .. })).count(), 1);

        // key by the document name: a new sheet keyed by file stem
        let sheet = parse_csv("name,conc,run,note\na.fasta,0,R1,first\nc,fast,R2,bad number\nd,4,R9,bad category\nmiss,1,R1,\na,2,R1,duplicate\nb,9,R2,overwrite\n");
        let mapping = default_mapping(&p, &sheet);
        let pl = plan(&p, &sheet, 0, &mapping).unwrap();
        let c = pl.counts();
        assert_eq!((c.ready, c.duplicates, c.unmatched, c.ambiguous, c.errors), (2, 1, 1, 0, 2), "{:?}", pl.rows);
        assert_eq!(c.overwrites, 1, "b already had a conc value");
        // conversion errors name the column and the value
        match &pl.rows[1].outcome {
            RowOutcome::ConversionError { column, value, message } => {
                assert_eq!((column.as_str(), value.as_str()), ("conc", "fast"));
                assert!(message.contains("not a number"), "{}", message);
            }
            other => panic!("expected conversion error, got {:?}", other),
        }
        match &pl.rows[2].outcome {
            RowOutcome::ConversionError { column, message, .. } => {
                assert_eq!(column, "run");
                assert!(message.contains("options"), "{}", message);
            }
            other => panic!("expected conversion error, got {:?}", other),
        }
        assert_eq!(pl.rows[3].outcome, RowOutcome::Unmatched);
        match &pl.rows[4].outcome {
            RowOutcome::DuplicateKey { first_row } => assert_eq!(*first_row, 0),
            other => panic!("expected duplicate, got {:?}", other),
        }
        match &pl.rows[5].outcome {
            RowOutcome::Ready { doc_id, changes, overwrites } => {
                assert_eq!(doc_id, &ids[1]);
                // note is ignored (not mapped); the blank note cell is not a change
                assert_eq!(changes, &vec![("conc".to_string(), Some("9".to_string())), ("run".to_string(), Some("R2".to_string()))]);
                assert_eq!(overwrites, &vec![("conc".to_string(), Some("7".to_string()))]);
                assert!(changes.iter().all(|(k, _)| k != "note"), "unmapped columns stay untouched");
            }
            other => panic!("expected ready, got {:?}", other),
        }

        // applying changes only the ready rows, as one undoable step; zero is stored as a value
        assert_eq!(p.doc(&ids[0]).unwrap().metadata.len(), 0);
        let res = pl.apply(&mut p).unwrap();
        assert_eq!(res.len(), 4);
        assert!(res.iter().all(|r| r.ok), "{:?}", res);
        assert_eq!(p.doc(&ids[0]).unwrap().metadata.get("conc").map(|s| s.as_str()), Some("0"));
        assert_eq!(p.doc(&ids[0]).unwrap().metadata.get("run").map(|s| s.as_str()), Some("R1"));
        assert_eq!(p.doc(&ids[1]).unwrap().metadata.get("conc").map(|s| s.as_str()), Some("9"));
        assert_eq!(p.doc(&ids[1]).unwrap().metadata.get("run").map(|s| s.as_str()), Some("R2"));
        // the rows with errors or duplicate keys changed nothing; unmapped columns stay empty
        assert!(p.doc(&ids[2]).unwrap().metadata.is_empty());
        assert!(p.doc(&ids[3]).unwrap().metadata.is_empty());
        assert_eq!(p.doc(&ids[1]).unwrap().metadata.get("sample"), None);
        p.undo_meta().unwrap();
        assert!(p.doc(&ids[0]).unwrap().metadata.is_empty(), "one undo reverts the whole import");
        assert_eq!(p.doc(&ids[1]).unwrap().metadata.get("conc").map(|s| s.as_str()), Some("7"));
        assert_eq!(p.undo_meta().unwrap().as_deref(), Some("Edit conc"), "the earlier single edit is still undoable on its own");
        assert!(p.undo_meta().unwrap().is_none());

        // zero is a value: importing 0 stores "0", not missing
        let zero = parse_csv("name,conc\na,0\n");
        let pl0 = plan(&p, &zero, 0, &default_mapping(&p, &zero)).unwrap();
        pl0.apply(&mut p).unwrap();
        assert_eq!(p.doc(&ids[0]).unwrap().metadata.get("conc").map(|s| s.as_str()), Some("0"));
        // blank cell leaves an existing value alone
        let blank = parse_csv("name,conc\na,\n");
        let plb = plan(&p, &blank, 0, &default_mapping(&p, &blank)).unwrap();
        match &plb.rows[0].outcome {
            RowOutcome::Ready { changes, .. } => assert!(changes.is_empty()),
            other => panic!("expected ready with no changes, got {:?}", other),
        }
    }

    #[test]
    fn ambiguous_names_require_ids_and_invalid_mappings_are_refused() {
        let t = tmp("ambig");
        let a1 = t.0.join("x/a.fasta");
        let a2 = t.0.join("y/a.fasta");
        fs::create_dir_all(a1.parent().unwrap()).unwrap();
        fs::create_dir_all(a2.parent().unwrap()).unwrap();
        fs::write(&a1, b">a\nATGAAATAA\n").unwrap();
        fs::write(&a2, b">a\nATGCCCTAA\n").unwrap();
        let mut p = Project::create(&t.0.join("proj"), "Ambig").unwrap();
        p.add_field("conc", FieldKind::Number, "", &[]).unwrap();
        let d1 = p.import(&a1, StorageChoice::Linked, None).unwrap();
        let d2 = p.import(&a2, StorageChoice::Linked, None).unwrap();
        let sheet = parse_csv("name,conc\na,5\n");
        let pl = plan(&p, &sheet, 0, &default_mapping(&p, &sheet)).unwrap();
        match &pl.rows[0].outcome {
            RowOutcome::Ambiguous(hits) => assert_eq!(hits, &vec![d1.id.clone(), d2.id.clone()]),
            other => panic!("expected ambiguous, got {:?}", other),
        }
        // importing by id resolves it
        let sheet = parse_csv(&format!("id,conc\n{},5\n", d2.id));
        let pl = plan(&p, &sheet, 0, &default_mapping(&p, &sheet)).unwrap();
        match &pl.rows[0].outcome {
            RowOutcome::Ready { doc_id, .. } => assert_eq!(doc_id, &d2.id),
            other => panic!("expected ready, got {:?}", other),
        }
        assert_eq!(p.doc(&d2.id).unwrap().metadata.get("conc"), None, "planning changes nothing");
        // invalid mapping or key column
        assert!(plan(&p, &sheet, 9, &default_mapping(&p, &sheet)).is_err());
        assert!(plan(&p, &sheet, 0, &[Some("nope".to_string()), None]).is_err());
        assert!(plan(&p, &sheet, 0, &[]).is_err());
    }

    #[test]
    fn export_writes_missing_as_empty_and_zero_as_zero_and_reads_back() {
        let (t, mut p, ids) = setup("export");
        p.set_meta(&ids[0], "conc", Some("0")).unwrap();
        p.set_meta(&ids[1], "run", Some("R2")).unwrap();
        let csv = export_csv(&p, &ids[..2]);
        let read_back = parse_csv(&csv);
        assert_eq!(read_back.headers, vec!["id", "name", "kind", "folder", "revision", "review", "updated", "sample", "conc (ng/µL)", "run"]);
        assert_eq!(read_back.rows.len(), 2);
        assert_eq!(read_back.rows[0][1], "a.fasta");
        assert_eq!(read_back.rows[0][2], "dna");
        assert_eq!(read_back.rows[0][8], "0", "zero is written as 0");
        assert_eq!(read_back.rows[1][7], "", "missing value is an empty cell");
        assert_eq!(read_back.rows[1][8], "7");
        assert_eq!(read_back.rows[1][9], "R2");
        assert_eq!(read_back.rows[0][9], "");
        // the sheet can be read from a file too (CSV path, and a damaged xlsx reports an error)
        let f = t.0.join("export.csv");
        fs::write(&f, &csv).unwrap();
        assert_eq!(read_sheet(&f).unwrap(), read_back);
        let bad = t.0.join("broken.xlsx");
        fs::write(&bad, b"PK not really a workbook").unwrap();
        assert!(read_sheet(&bad).is_err());
        // a value with a comma is quoted and survives a round trip
        p.set_meta(&ids[1], "sample", Some("S-2")).unwrap();
        p.add_field("remark", FieldKind::Text, "", &[]).unwrap();
        p.set_meta(&ids[1], "remark", Some("a,b \"quoted\"")).unwrap();
        let again = parse_csv(&export_csv(&p, &ids[..2]));
        assert_eq!(again.rows[1].last().unwrap(), "a,b \"quoted\"");
        let _ = DocKind::Dna;
    }
}
