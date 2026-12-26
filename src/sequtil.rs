//! Low-level nucleotide / protein sequence utilities.

use std::collections::HashMap;

/// Complement a single IUPAC nucleotide code.
pub fn complement_base(b: u8) -> u8 {
    match b.to_ascii_uppercase() {
        b'A' => b'T',
        b'T' => b'A',
        b'U' => b'A',
        b'C' => b'G',
        b'G' => b'C',
        b'R' => b'Y',
        b'Y' => b'R',
        b'S' => b'S',
        b'W' => b'W',
        b'K' => b'M',
        b'M' => b'K',
        b'B' => b'V',
        b'V' => b'B',
        b'D' => b'H',
        b'H' => b'D',
        b'N' => b'N',
        other => other,
    }
}

/// Reverse complement of a sequence of bases.
pub fn revcomp(seq: &[u8]) -> Vec<u8> {
    seq.iter().rev().map(|&b| complement_base(b)).collect()
}

/// Reverse complement of a string.
pub fn revcomp_str(s: &str) -> String {
    let v: Vec<u8> = s.bytes().map(|b| b.to_ascii_uppercase()).collect();
    String::from_utf8(revcomp(&v)).unwrap_or_default()
}

/// Complement of a string (no reversal).
pub fn complement_str(s: &str) -> String {
    s.bytes()
        .map(|b| complement_base(b.to_ascii_uppercase()) as char)
        .collect()
}

/// Clean raw sequence text into uppercase sequence letters (strips whitespace, digits, punctuation).
pub fn clean_seq_text(text: &str) -> Vec<u8> {
    text.bytes()
        .map(|b| b.to_ascii_uppercase())
        .filter(|b| matches!(b, b'A' | b'C' | b'G' | b'T' | b'U' | b'R' | b'Y' | b'S' | b'W' | b'K' | b'M' | b'B' | b'D' | b'H' | b'V' | b'N'))
        .collect()
}

/// True if every character is a plain A/C/G/T/U base.
pub fn is_plain_bases(seq: &[u8]) -> bool {
    seq.iter().all(|b| matches!(b, b'A' | b'C' | b'G' | b'T' | b'U'))
}

/// GC content as a percentage (0..100).
pub fn gc_content(seq: &[u8]) -> f64 {
    if seq.is_empty() {
        return 0.0;
    }
    let gc = seq
        .iter()
        .filter(|&&b| matches!(b.to_ascii_uppercase(), b'G' | b'C' | b'S'))
        .count();
    gc as f64 * 100.0 / seq.len() as f64
}

/// Unified nearest-neighbour parameters (SantaLucia 1998): enthalpy (kcal/mol) and entropy
/// (cal/mol/K) of a perfect duplex — initiation, the stacks of `s` and the terminal AT penalties.
/// `s` must be non-empty, upper-case and made of A, C, G and T only.
fn nn_terms(s: &[u8]) -> (f64, f64) {
    let n = s.len();
    let nn: HashMap<&[u8], (f64, f64)> = {
        let mut m = HashMap::new();
        m.insert(&b"AA"[..], (-7.9, -22.2));
        m.insert(&b"TT"[..], (-7.9, -22.2));
        m.insert(&b"AT"[..], (-7.2, -20.4));
        m.insert(&b"TA"[..], (-7.2, -21.3));
        m.insert(&b"CA"[..], (-8.5, -22.7));
        m.insert(&b"TG"[..], (-8.5, -22.7));
        m.insert(&b"GT"[..], (-8.4, -22.4));
        m.insert(&b"AC"[..], (-8.4, -22.4));
        m.insert(&b"CT"[..], (-7.8, -21.0));
        m.insert(&b"AG"[..], (-7.8, -21.0));
        m.insert(&b"GA"[..], (-8.2, -22.2));
        m.insert(&b"TC"[..], (-8.2, -22.2));
        m.insert(&b"CG"[..], (-10.6, -27.2));
        m.insert(&b"GC"[..], (-9.8, -24.4));
        m.insert(&b"GG"[..], (-8.0, -19.9));
        m.insert(&b"CC"[..], (-8.0, -19.9));
        m
    };
    let mut dh = 0.2; // initiation
    let mut ds = -5.7;
    for w in s.windows(2) {
        if let Some(&(h, e)) = nn.get(w) {
            dh += h;
            ds += e;
        } else {
            // ambiguous base: approximate with AT
            dh += -7.2;
            ds += -20.4;
        }
    }
    // terminal AT penalty
    if matches!(s[0], b'A' | b'T') {
        dh += 2.2;
        ds += 6.9;
    }
    if matches!(s[n - 1], b'A' | b'T') {
        dh += 2.2;
        ds += 6.9;
    }
    (dh, ds)
}

/// Approximate free energy of a perfect duplex at 37 °C in kcal/mol, from the same SantaLucia
/// 1998 unified nearest-neighbour terms as [`tm_nn`] (1 M Na+ standard state, no salt correction).
/// Negative values mean a favourable duplex; every stack adds roughly −1 to −2.5 kcal/mol.
pub fn duplex_dg37(seq: &[u8]) -> f64 {
    let s: Vec<u8> = seq
        .iter()
        .map(|b| b.to_ascii_uppercase())
        .filter(|b| matches!(b, b'A' | b'C' | b'G' | b'T'))
        .collect();
    if s.is_empty() {
        return 0.0;
    }
    let (dh, ds) = nn_terms(&s);
    dh - 310.15 * ds / 1000.0
}

/// Melting temperature estimate (nearest-neighbour, SantaLucia 1998 unified parameters).
/// `na_mm` sodium concentration in mM (default 50), `primer_nm` strand concentration in nM (default 250).
pub fn tm_nn(seq: &[u8], na_mm: f64, primer_nm: f64) -> f64 {
    let s: Vec<u8> = seq
        .iter()
        .map(|b| b.to_ascii_uppercase())
        .filter(|b| matches!(b, b'A' | b'C' | b'G' | b'T'))
        .collect();
    let n = s.len();
    if n == 0 {
        return 0.0;
    }
    if n < 8 {
        // Too short for NN reliably; use Wallace-ish estimate.
        let gc = gc_content(&s);
        return 2.0 * (n as f64 - gc * n as f64 / 100.0) + 4.0 * (gc * n as f64 / 100.0);
    }
    let (dh, ds) = nn_terms(&s);
    let r = 1.987;
    let ct = primer_nm * 1e-9;
    let salt_corr = 16.6 * (na_mm / 1000.0).max(1e-6).log10();
    let denom = ds + r * (ct / 4.0).ln();
    if denom == 0.0 {
        return 0.0;
    }
    let tm = (dh * 1000.0) / denom - 273.15 + salt_corr;
    tm
}

/// Default Tm (50 mM Na+, 250 nM oligo).
pub fn tm_default(seq: &[u8]) -> f64 {
    tm_nn(seq, 50.0, 250.0)
}

/// Translate DNA with the standard genetic code starting at `frame` (0,1,2) until a stop codon or end.
pub fn translate_frame(seq: &[u8], frame: usize) -> String {
    let mut out = String::new();
    let mut i = frame;
    while i + 3 <= seq.len() {
        let codon = [
            seq[i].to_ascii_uppercase(),
            seq[i + 1].to_ascii_uppercase(),
            seq[i + 2].to_ascii_uppercase(),
        ];
        out.push(codon_aa(codon));
        i += 3;
    }
    out
}

/// Translate entire sequence including internal stops and trailing stop.
pub fn translate_all(seq: &[u8], frame: usize) -> String {
    translate_frame(seq, frame)
}

/// Standard genetic code (table 1).
pub fn codon_aa(c: [u8; 3]) -> char {
    match &c {
        b"TTT" | b"TTC" => 'F',
        b"TTA" | b"TTG" | b"CTT" | b"CTC" | b"CTA" | b"CTG" => 'L',
        b"ATT" | b"ATC" | b"ATA" => 'I',
        b"ATG" => 'M',
        b"GTT" | b"GTC" | b"GTA" | b"GTG" => 'V',
        b"TCT" | b"TCC" | b"TCA" | b"TCG" | b"AGT" | b"AGC" => 'S',
        b"CCT" | b"CCC" | b"CCA" | b"CCG" => 'P',
        b"ACT" | b"ACC" | b"ACA" | b"ACG" => 'T',
        b"GCT" | b"GCC" | b"GCA" | b"GCG" => 'A',
        b"TAT" | b"TAC" => 'Y',
        b"TAA" | b"TAG" | b"TGA" => '*',
        b"CAT" | b"CAC" => 'H',
        b"CAA" | b"CAG" => 'Q',
        b"AAT" | b"AAC" => 'N',
        b"AAA" | b"AAG" => 'K',
        b"GAT" | b"GAC" => 'D',
        b"GAA" | b"GAG" => 'E',
        b"TGT" | b"TGC" => 'C',
        b"TGG" => 'W',
        b"CGT" | b"CGC" | b"CGA" | b"CGG" | b"AGA" | b"AGG" => 'R',
        b"GGT" | b"GGC" | b"GGA" | b"GGG" => 'G',
        _ => 'X',
    }
}

/// Three-letter amino acid code for display.
pub fn aa_three_letter(a: char) -> &'static str {
    match a {
        'A' => "Ala", 'R' => "Arg", 'N' => "Asn", 'D' => "Asp", 'C' => "Cys",
        'Q' => "Gln", 'E' => "Glu", 'G' => "Gly", 'H' => "His", 'I' => "Ile",
        'L' => "Leu", 'K' => "Lys", 'M' => "Met", 'F' => "Phe", 'P' => "Pro",
        'S' => "Ser", 'T' => "Thr", 'W' => "Trp", 'Y' => "Tyr", 'V' => "Val",
        '*' => "***", 'X' => "Xaa", _ => "   ",
    }
}

/// Average molecular weight (Da) of a protein sequence (residue masses + water).
pub fn protein_mw(protein: &str) -> f64 {
    let mut mw = 18.01528;
    for ch in protein.chars() {
        mw += match ch {
            'A' => 71.0788, 'R' => 156.1875, 'N' => 114.1038, 'D' => 115.0886,
            'C' => 103.1388, 'E' => 129.1155, 'Q' => 128.1307, 'G' => 57.0519,
            'H' => 137.1411, 'I' | 'L' => 113.1594, 'K' => 128.1741, 'M' => 131.1926,
            'F' => 147.1766, 'P' => 97.1167, 'S' => 87.0782, 'T' => 101.1051,
            'W' => 186.2132, 'Y' => 163.1760, 'V' => 99.1326, _ => 0.0,
        };
    }
    mw
}

/// IUPAC nucleotide expansion: returns true if `base` matches IUPAC `code`.
pub fn iupac_base_matches(code: u8, base: u8) -> bool {
    let base = base.to_ascii_uppercase();
    match code.to_ascii_uppercase() {
        b'A' => base == b'A',
        b'C' => base == b'C',
        b'G' => base == b'G',
        b'T' | b'U' => base == b'T' || base == b'U',
        b'R' => base == b'A' || base == b'G',
        b'Y' => base == b'C' || base == b'T' || base == b'U',
        b'S' => base == b'G' || base == b'C',
        b'W' => base == b'A' || base == b'T' || base == b'U',
        b'K' => base == b'G' || base == b'T' || base == b'U',
        b'M' => base == b'A' || base == b'C',
        b'B' => matches!(base, b'C' | b'G' | b'T' | b'U'),
        b'D' => matches!(base, b'A' | b'G' | b'T' | b'U'),
        b'H' => matches!(base, b'A' | b'C' | b'T' | b'U'),
        b'V' => matches!(base, b'A' | b'C' | b'G'),
        b'N' => true,
        _ => false,
    }
}

/// Does `pattern` (IUPAC) match `seq` starting at 0? Returns false if seq shorter.
pub fn iupac_matches_at(pattern: &[u8], seq: &[u8]) -> bool {
    if seq.len() < pattern.len() {
        return false;
    }
    pattern
        .iter()
        .zip(seq.iter())
        .all(|(&c, &b)| iupac_base_matches(c, b))
}

/// Find all positions where `pattern` (IUPAC) matches the top strand.
/// If `circular`, matches may wrap around the origin (positions are in 0..len).
pub fn find_iupac(seq: &[u8], pattern: &[u8], circular: bool) -> Vec<usize> {
    let n = seq.len();
    let m = pattern.len();
    if m == 0 || n == 0 || m > n {
        // allow m == n circular single-site
        if circular && m == n && n > 0 && iupac_matches_at(pattern, seq) {
            return vec![0];
        }
        return vec![];
    }
    let mut out = Vec::new();
    if circular {
        for i in 0..n {
            let mut ok = true;
            for j in 0..m {
                if !iupac_base_matches(pattern[j], seq[(i + j) % n]) {
                    ok = false;
                    break;
                }
            }
            if ok {
                out.push(i);
            }
        }
    } else {
        for i in 0..=n - m {
            if iupac_matches_at(pattern, &seq[i..i + m]) {
                out.push(i);
            }
        }
    }
    out
}

/// Strip HTML tags and decode basic entities, collapsing whitespace.
pub fn html_to_text(s: &str) -> String {
    // Two passes: .dna notes sometimes store doubly-escaped HTML
    let mut cur = s.to_string();
    for _ in 0..2 {
        if cur.contains("&lt;") && cur.contains("&gt;") {
            cur = unescape_entities(&cur);
        } else {
            break;
        }
    }
    let mut out = String::new();
    let mut in_tag = false;
    for ch in cur.chars() {
        match ch {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let out = unescape_entities(&out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn unescape_entities(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

/// Escape text for XML attribute or content.
pub fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Parse a ".dna" format "a-b" 1-based inclusive range into 0-based half-open (start, end).
/// If `b < a` the range wraps the origin and `end` becomes `origin_len + b`.
pub fn parse_range(s: &str, origin_len: usize) -> Option<(usize, usize)> {
    let (a, b) = s.split_once('-')?;
    let a: usize = a.trim().parse().ok()?;
    let b: usize = b.trim().parse().ok()?;
    if a == 0 {
        return None;
    }
    let start = a - 1;
    let end = if b >= a { b } else { origin_len + b };
    Some((start, end))
}

/// Convert 0-based half-open (start, end) with possible wrap into the ".dna" format "a-b" 1-based inclusive.
pub fn format_range(start: usize, end: usize, origin_len: usize) -> String {
    let a = start + 1;
    let b = if end > origin_len { end - origin_len } else { end };
    format!("{}-{}", a, b)
}

/// Split a possibly-wrapping half-open range into non-wrapping pieces within [0, len).
pub fn range_pieces(start: usize, end: usize, len: usize) -> Vec<(usize, usize)> {
    if len == 0 || end <= start {
        return vec![];
    }
    if start >= len {
        return range_pieces(start - len, end - len, len);
    }
    if end <= len {
        vec![(start, end)]
    } else if end <= start + len {
        vec![(start, len), (0, end - len)]
    } else {
        // extremely long wrap: clamp
        vec![(start, len), (0, len)]
    }
}

/// Format a number with thousands separators.
pub fn fmt_int(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Slice a circular or linear sequence between two top-strand coordinates (may wrap).
pub fn slice_circular(seq: &[u8], start: usize, end: usize) -> Vec<u8> {
    let n = seq.len();
    if n == 0 {
        return vec![];
    }
    let s = start % n;
    let e = end % n;
    if end >= start && end - start <= n && s <= e {
        seq[s..e].to_vec()
    } else if s < e {
        seq[s..e].to_vec()
    } else if s > e {
        let mut v = seq[s..].to_vec();
        v.extend_from_slice(&seq[..e]);
        v
    } else if end > start {
        seq.to_vec()
    } else {
        vec![]
    }
}

/// Wall-clock local time string (UTC) for history timestamps "YYYY-MM-DD HH:MM".
pub fn now_timestamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86400;
    let rem = secs % 86400;
    let (h, mi) = (rem / 3600, (rem % 3600) / 60);
    // civil from days (Howard Hinnant algorithm)
    let z = days as i64 + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02} {:02}:{:02} UTC", y, m, d, h, mi)
}

/// Write `bytes` to `path` safely: the data goes to a temporary file in the same folder first,
/// is flushed to disk, and only then replaces `path` with an atomic rename. A failed write never
/// leaves a half-written destination behind, and an existing file keeps its old contents until
/// the new data is complete.
pub fn atomic_write(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".to_string());
    // Unique staging name next to the destination: same filesystem, so the rename is atomic.
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dir.join(format!(".{}.{}.{}.tmp", name, std::process::id(), n));
    let staged = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = staged {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revcomp_basic() {
        assert_eq!(revcomp_str("GAATTC"), "GAATTC");
        assert_eq!(revcomp_str("ATGGTG"), "CACCAT");
    }

    #[test]
    fn translate_basic() {
        assert_eq!(translate_frame(b"ATGGTGAGCAAGGGCGAGGAGCTGTTC", 0), "MVSKGEELF");
        let p = translate_frame(b"ATGGTGTCT", 0);
        assert_eq!(p, "MVS");
    }

    #[test]
    fn iupac_find_works() {
        let seq = b"GGATCCGGTACCGAGCTCGGATCC";
        assert_eq!(find_iupac(seq, b"GGATCC", false), vec![0, 18]);
        assert_eq!(find_iupac(seq, b"GGTNCC", false), vec![6]);
    }

    #[test]
    fn range_parsing() {
        let (s, e) = parse_range("489-505", 2686).unwrap();
        assert_eq!((s, e), (488, 505));
        assert_eq!(format_range(488, 505, 2686), "489-505");
        let (s, e) = parse_range("2680-100", 2686).unwrap();
        assert_eq!((s, e), (2679, 2786));
        assert_eq!(range_pieces(s, e, 2686), vec![(2679, 2686), (0, 100)]);
        assert_eq!(format_range(s, e, 2686), "2680-100");
    }

    #[test]
    fn circular_find() {
        let seq = b"ATTCGGGGGGGGA"; // GAATTC spans origin: positions 11,12,0,1,2,3 -> "GAATTC"
        let hits = find_iupac(seq, b"GAATTC", true);
        assert_eq!(hits, vec![11]);
    }

    #[test]
    fn tm_reasonable() {
        let tm = tm_default(b"GTCACTGGATCCTTACTTGTACAGCTCGTCCA");
        assert!(tm > 55.0 && tm < 75.0, "tm={tm}");
    }
}
