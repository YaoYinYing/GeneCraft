//! Sequence alignment: substitution matrices in the standard EMBOSS lower-triangle text
//! format, affine-gap pairwise alignment (Needleman–Wunsch / Smith–Waterman) and
//! centre-star multiple sequence alignment. The bundled matrices are canonical published
//! scoring tables (see the header of each file and `assets/SOURCES.toml`).

pub const MATRIX_DNAFULL: &str = include_str!("../assets/matrices/dnafull.txt");
pub const MATRIX_NUC44: &str = include_str!("../assets/matrices/nuc44.txt");
pub const MATRIX_BLOSUM62: &str = include_str!("../assets/matrices/blosum62.txt");
pub const MATRIX_PAM250: &str = include_str!("../assets/matrices/pam250.txt");

/// A symmetric scoring matrix parsed from the EMBOSS lower-triangle text format:
/// first token = alphabet, then `n*(n+1)/2` integers (rows of the lower triangle).
#[derive(Clone, Debug, PartialEq)]
pub struct Matrix {
    pub name: String,
    pub alphabet: Vec<u8>,
    pub size: usize,
    /// Row-major `size × size` matrix.
    pub scores: Vec<i32>,
    pub min_score: i32,
}

impl Matrix {
    pub fn parse(name: &str, text: &str) -> Result<Matrix, String> {
        // Lines starting with '#' are comments (provenance headers of the bundled files).
        let body: String = text
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .collect::<Vec<_>>()
            .join("\n");
        let mut toks = body.split_whitespace();
        let alpha = toks.next().ok_or_else(|| format!("{name}: empty matrix"))?;
        let alphabet: Vec<u8> = alpha.bytes().map(|b| b.to_ascii_uppercase()).collect();
        let size = alphabet.len();
        let need = size * (size + 1) / 2;
        let mut lower = Vec::with_capacity(need);
        for t in toks {
            lower.push(t.parse::<i32>().map_err(|_| format!("{name}: bad matrix value '{t}'"))?);
        }
        if size == 0 || lower.len() != need {
            return Err(format!("{name}: expected {need} values for {} letters, found {}", size, lower.len()));
        }
        let mut scores = vec![0i32; size * size];
        let mut k = 0;
        for i in 0..size {
            for j in 0..=i {
                let v = lower[k];
                k += 1;
                scores[i * size + j] = v;
                scores[j * size + i] = v;
            }
        }
        let min_score = scores.iter().copied().min().unwrap_or(-1);
        Ok(Matrix { name: name.to_string(), alphabet, size, scores, min_score })
    }

    pub fn index(&self, b: u8) -> Option<usize> {
        let u = b.to_ascii_uppercase();
        self.alphabet.iter().position(|&a| a == u)
    }

    /// Score of pairing residues `a` and `b`; letters outside the alphabet score `min_score`.
    pub fn score(&self, a: u8, b: u8) -> i32 {
        match (self.index(a), self.index(b)) {
            (Some(i), Some(j)) => self.scores[i * self.size + j],
            _ => self.min_score,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Molecule {
    Dna,
    Protein,
}

impl Molecule {
    pub fn label(&self) -> &'static str {
        match self {
            Molecule::Dna => "DNA",
            Molecule::Protein => "Protein",
        }
    }
    /// The matrices offered for this molecule, with their default gap costs.
    pub fn matrices(&self) -> Vec<(&'static str, &'static str, &'static str, i32, i32)> {
        // (label, file name, matrix text, default gap open, default gap extend)
        match self {
            Molecule::Dna => vec![
                ("DNAFULL", "dnafull.txt", MATRIX_DNAFULL, 10, 1),
                ("NUC44", "nuc44.txt", MATRIX_NUC44, 10, 1),
            ],
            Molecule::Protein => vec![
                ("BLOSUM62", "blosum62.txt", MATRIX_BLOSUM62, 11, 1),
                ("PAM250", "pam250.txt", MATRIX_PAM250, 10, 1),
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignMode {
    /// Needleman–Wunsch: align the complete sequences end to end.
    Global,
    /// Smith–Waterman: find the best-scoring local segment.
    Local,
}

impl AlignMode {
    pub fn label(&self) -> &'static str {
        match self {
            AlignMode::Global => "Global",
            AlignMode::Local => "Local",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AlignParams {
    pub mode: AlignMode,
    /// Cost of opening a gap (positive number).
    pub gap_open: i32,
    /// Cost of every gap position (positive number).
    pub gap_extend: i32,
}

impl Default for AlignParams {
    fn default() -> Self {
        AlignParams { mode: AlignMode::Global, gap_open: 10, gap_extend: 1 }
    }
}

/// Result of aligning two sequences: both aligned rows have the same length and use
/// `b'-'` for gaps.
#[derive(Clone, Debug, PartialEq)]
pub struct PairAlignment {
    pub a_aligned: Vec<u8>,
    pub b_aligned: Vec<u8>,
    pub score: i32,
    /// Columns where both rows have a residue that is identical.
    pub identical: usize,
    /// Columns where both rows have a residue (no gap).
    pub paired: usize,
    /// Columns with a gap in either row.
    pub gaps: usize,
    /// 0-based position in the first sequence where the alignment starts.
    pub start_a: usize,
    /// 0-based position in the second sequence where the alignment starts.
    pub start_b: usize,
}

impl PairAlignment {
    pub fn identity(&self) -> f32 {
        if self.paired == 0 {
            0.0
        } else {
            self.identical as f32 / self.paired as f32
        }
    }

    /// Match line: `|` identical residue, `:` conservative substitution (positive score),
    /// ` ` otherwise (mismatch or gap).
    pub fn match_line(&self, matrix: &Matrix) -> Vec<u8> {
        self.a_aligned
            .iter()
            .zip(self.b_aligned.iter())
            .map(|(&x, &y)| {
                if x == b'-' || y == b'-' {
                    b' '
                } else if x == y {
                    b'|'
                } else if matrix.score(x, y) > 0 {
                    b':'
                } else if matches!(x, b'A' | b'G') && matches!(y, b'A' | b'G') || matches!(x, b'C' | b'T' | b'U') && matches!(y, b'C' | b'T' | b'U') {
                    // transition (purine↔purine / pyrimidine↔pyrimidine) in nucleotide alignments
                    b'.'
                } else {
                    b' '
                }
            })
            .collect()
    }

    /// Human-readable summary line.
    pub fn summary(&self, matrix: &Matrix, mode: AlignMode, p: &AlignParams) -> String {
        format!(
            "{} alignment · {} · gap open {}, extend {} · score {} · {:.1}% identity ({}/{}) · {} gap column(s)",
            mode.label(),
            matrix.name,
            p.gap_open,
            p.gap_extend,
            self.score,
            self.identity() * 100.0,
            self.identical,
            self.paired,
            self.gaps
        )
    }
}

/// Upper-case letters only (all other characters are dropped).
pub fn clean_seq(seq: &[u8]) -> Vec<u8> {
    seq.iter().filter(|b| b.is_ascii_alphabetic()).map(|b| b.to_ascii_uppercase()).collect()
}

const NEG: i32 = i32::MIN / 4;

// traceback codes
const ST_M: usize = 0;
const ST_X: usize = 1; // gap in b (consumes a)
const ST_Y: usize = 2; // gap in a (consumes b)
const SRC_STOP: u8 = 3;

fn tb_get(tb: &[u8], w: usize, i: usize, j: usize, state: usize) -> u8 {
    (tb[i * w + j] >> (state * 2)) & 3
}
fn tb_set(tb: &mut [u8], w: usize, i: usize, j: usize, state: usize, src: u8) {
    tb[i * w + j] |= (src & 3) << (state * 2);
}

/// Affine-gap pairwise alignment. In `Global` mode both sequences are aligned end to end;
/// in `Local` mode only the best-scoring local segment is returned (and `start_a`/`start_b`
/// give its position in the original sequences).
pub fn align_pair(a: &[u8], b: &[u8], matrix: &Matrix, p: &AlignParams) -> PairAlignment {
    let a = clean_seq(a);
    let b = clean_seq(b);
    let n = a.len();
    let m = b.len();
    if n == 0 || m == 0 {
        let al = if n == 0 { vec![b'-'; m] } else { a.clone() };
        let bl = if n == 0 { b.clone() } else { vec![b'-'; n] };
        return PairAlignment { a_aligned: al, b_aligned: bl, score: 0, identical: 0, paired: 0, gaps: n + m, start_a: 0, start_b: 0 };
    }
    let go = p.gap_open.max(0);
    let ge = p.gap_extend.max(0);
    let local = p.mode == AlignMode::Local;
    let w = m + 1;
    let mut tb = vec![0u8; (n + 1) * w];

    let mut prev_m = vec![NEG; w];
    let mut prev_x = vec![NEG; w];
    let mut prev_y = vec![NEG; w];
    let mut cur_m = vec![NEG; w];
    let mut cur_x = vec![NEG; w];
    let mut cur_y = vec![NEG; w];

    // row 0
    if local {
        for j in 0..=m {
            prev_m[j] = 0;
        }
    } else {
        prev_m[0] = 0;
        for j in 1..=m {
            prev_y[j] = -(go + ge * j as i32);
            // Y sources are state codes: 0 = open from M, ST_Y = extend the gap
            tb_set(&mut tb, w, 0, j, ST_Y, if j == 1 { 0 } else { ST_Y as u8 });
        }
    }

    let mut best = (if local { 0 } else { NEG }, 0usize, 0usize, ST_M);

    for i in 1..=n {
        // column 0
        cur_m[0] = if local { 0 } else { NEG };
        cur_x[0] = if local { NEG } else { -(go + ge * i as i32) };
        cur_y[0] = NEG;
        if !local {
            tb_set(&mut tb, w, i, 0, ST_X, if i == 1 { 0 } else { 1 });
        }
        for j in 1..=m {
            let s = matrix.score(a[i - 1], b[j - 1]);
            // ---- M: pair a[i-1] with b[j-1]
            let mut mv = prev_m[j - 1];
            let mut msrc = 0u8;
            if prev_x[j - 1] > mv {
                mv = prev_x[j - 1];
                msrc = 1;
            }
            if prev_y[j - 1] > mv {
                mv = prev_y[j - 1];
                msrc = 2;
            }
            let mut mscore = if mv <= NEG / 2 { NEG } else { mv + s };
            if local && mscore < 0 {
                mscore = 0;
                msrc = SRC_STOP;
            }
            // ---- X: gap in b
            let mut xscore = NEG;
            let mut xsrc = 0u8;
            if prev_m[j] > NEG / 2 {
                xscore = prev_m[j] - go - ge;
                xsrc = 0;
            }
            if prev_x[j] > NEG / 2 && prev_x[j] - ge > xscore {
                xscore = prev_x[j] - ge;
                xsrc = 1;
            }
            // ---- Y: gap in a
            let mut yscore = NEG;
            let mut ysrc = 0u8;
            if cur_m[j - 1] > NEG / 2 {
                yscore = cur_m[j - 1] - go - ge;
                ysrc = 0;
            }
            if cur_y[j - 1] > NEG / 2 && cur_y[j - 1] - ge > yscore {
                yscore = cur_y[j - 1] - ge;
                ysrc = ST_Y as u8; // extend the gap in a
            }
            cur_m[j] = mscore;
            cur_x[j] = xscore;
            cur_y[j] = yscore;
            tb_set(&mut tb, w, i, j, ST_M, msrc);
            tb_set(&mut tb, w, i, j, ST_X, xsrc);
            tb_set(&mut tb, w, i, j, ST_Y, ysrc);
            if local {
                if mscore > best.0 {
                    best = (mscore, i, j, ST_M);
                }
                if xscore > best.0 {
                    best = (xscore, i, j, ST_X);
                }
                if yscore > best.0 {
                    best = (yscore, i, j, ST_Y);
                }
            }
        }
        std::mem::swap(&mut prev_m, &mut cur_m);
        std::mem::swap(&mut prev_x, &mut cur_x);
        std::mem::swap(&mut prev_y, &mut cur_y);
    }

    if !local {
        let (m_end, x_end, y_end) = (prev_m[m], prev_x[m], prev_y[m]);
        let mut st = ST_M;
        let mut sc = m_end;
        if x_end > sc {
            sc = x_end;
            st = ST_X;
        }
        if y_end > sc {
            sc = y_end;
            st = ST_Y;
        }
        best = (sc, n, m, st);
    }

    // ---- traceback ----
    let (score, mut i, mut j, mut state) = best;
    let mut ra: Vec<u8> = Vec::new();
    let mut rb: Vec<u8> = Vec::new();
    if local && score <= 0 {
        return PairAlignment { a_aligned: ra, b_aligned: rb, score: 0, identical: 0, paired: 0, gaps: 0, start_a: 0, start_b: 0 };
    }
    let mut guard = n + m + 4;
    while guard > 0 && (i > 0 || j > 0) {
        guard -= 1;
        match state {
            ST_M => {
                if i == 0 || j == 0 {
                    break;
                }
                let src = tb_get(&tb, w, i, j, ST_M);
                if src == SRC_STOP {
                    break;
                }
                ra.push(a[i - 1]);
                rb.push(b[j - 1]);
                i -= 1;
                j -= 1;
                state = src as usize;
            }
            ST_X => {
                if i == 0 {
                    break;
                }
                let src = tb_get(&tb, w, i, j, ST_X);
                ra.push(a[i - 1]);
                rb.push(b'-');
                i -= 1;
                state = src as usize;
            }
            _ => {
                if j == 0 {
                    break;
                }
                let src = tb_get(&tb, w, i, j, ST_Y);
                ra.push(b'-');
                rb.push(b[j - 1]);
                j -= 1;
                state = src as usize;
            }
        }
    }
    ra.reverse();
    rb.reverse();
    let start_a = i;
    let start_b = j;

    let mut identical = 0usize;
    let mut paired = 0usize;
    let mut gaps = 0usize;
    for (&x, &y) in ra.iter().zip(rb.iter()) {
        match (x == b'-', y == b'-') {
            (false, false) => {
                paired += 1;
                if x == y {
                    identical += 1;
                }
            }
            _ => gaps += 1,
        }
    }
    PairAlignment { a_aligned: ra, b_aligned: rb, score, identical, paired, gaps, start_a, start_b }
}

/// Aligned rows of a multiple sequence alignment plus the consensus of every column.
#[derive(Clone, Debug, PartialEq)]
pub struct MultiAlignment {
    /// Aligned rows (equal length, `b'-'` for gaps), in the order of the input sequences.
    pub rows: Vec<Vec<u8>>,
    /// Consensus per column: uppercase base when every non-gap row agrees, lowercase for a
    /// strict majority, `' '` when there is no majority.
    pub consensus: Vec<u8>,
    /// Fraction of non-gap rows in the column that agree with the consensus call.
    pub column_support: Vec<f32>,
}

impl MultiAlignment {
    pub fn cols(&self) -> usize {
        self.rows.first().map(|r| r.len()).unwrap_or(0)
    }
    /// Identity of row `r` to the consensus (columns where the row has the consensus residue).
    pub fn row_identity(&self, r: usize) -> (usize, usize) {
        let mut same = 0usize;
        let mut tot = 0usize;
        if let Some(row) = self.rows.get(r) {
            for (c, &ch) in row.iter().enumerate() {
                if ch == b'-' {
                    continue;
                }
                tot += 1;
                if let Some(&cons) = self.consensus.get(c) {
                    if cons != b' ' && cons.to_ascii_uppercase() == ch.to_ascii_uppercase() {
                        same += 1;
                    }
                }
            }
        }
        (same, tot)
    }
    /// Number of completely conserved columns: every row has the same residue (no gaps).
    pub fn conserved_columns(&self) -> usize {
        let cols = self.cols();
        (0..cols)
            .filter(|&c| {
                let first = self.rows[0].get(c).copied().unwrap_or(b'-');
                first != b'-' && self.rows.iter().all(|r| r.get(c).copied().unwrap_or(b'-') == first)
            })
            .count()
    }
}

/// Centre-star multiple sequence alignment: every sequence is aligned pairwise to the
/// most similar ("centre") sequence and the pairwise alignments are merged through the
/// centre, so columns stay consistent across all rows. Always uses global alignment.
pub fn align_multiple(seqs: &[Vec<u8>], matrix: &Matrix, p: &AlignParams) -> MultiAlignment {
    let cleaned: Vec<Vec<u8>> = seqs.iter().map(|s| clean_seq(s)).collect();
    let k = cleaned.len();
    if k == 0 {
        return MultiAlignment { rows: Vec::new(), consensus: Vec::new(), column_support: Vec::new() };
    }
    let mut gp = p.clone();
    gp.mode = AlignMode::Global;
    if k == 1 {
        let row = cleaned[0].clone();
        let support = vec![1.0; row.len()];
        return MultiAlignment { consensus: row.clone(), rows: vec![row], column_support: support };
    }

    // pairwise identities to pick the centre sequence
    let mut ident = vec![vec![0.0f32; k]; k];
    for i in 0..k {
        for j in (i + 1)..k {
            let pa = align_pair(&cleaned[i], &cleaned[j], matrix, &gp);
            ident[i][j] = pa.identity();
            ident[j][i] = pa.identity();
        }
    }
    let mut centre = 0usize;
    let mut best_sum = f32::MIN;
    for i in 0..k {
        let s: f32 = (0..k).filter(|&j| j != i).map(|j| ident[i][j]).sum();
        if s > best_sum + 1e-6 {
            best_sum = s;
            centre = i;
        }
    }

    // map every row onto the centre: `at[pos]` = residue aligned with centre base `pos`,
    // `before[pos]` = residues the row has in columns where the centre has a gap, in order.
    struct RowMap {
        at: Vec<u8>,
        before: Vec<Vec<u8>>,
    }
    let c_len = cleaned[centre].len();
    let mut maps: Vec<RowMap> = Vec::with_capacity(k);
    for r in 0..k {
        if r == centre {
            maps.push(RowMap { at: cleaned[centre].clone(), before: vec![Vec::new(); c_len + 1] });
            continue;
        }
        let pa = align_pair(&cleaned[centre], &cleaned[r], matrix, &gp);
        let mut at = Vec::with_capacity(c_len);
        let mut before: Vec<Vec<u8>> = vec![Vec::new(); c_len + 1];
        let mut pos = 0usize;
        if pa.a_aligned.len() == pa.b_aligned.len() {
            for (&cc, &rc) in pa.a_aligned.iter().zip(pa.b_aligned.iter()) {
                if cc == b'-' {
                    before[pos.min(c_len)].push(rc);
                } else {
                    at.push(rc);
                    pos += 1;
                }
            }
        }
        // Safety net: if the pairwise alignment did not cover the centre exactly, fall back to
        // a plain ungapped copy of the sequence.
        if at.len() != c_len {
            at = cleaned[r].iter().take(c_len).copied().collect();
            at.resize(c_len, b'-');
            before = vec![Vec::new(); c_len + 1];
        }
        maps.push(RowMap { at, before });
    }

    // assemble the columns
    let mut rows: Vec<Vec<u8>> = vec![Vec::new(); k];
    let push_extra = |rows: &mut Vec<Vec<u8>>, maps: &[RowMap], pos: usize| {
        let mx = maps.iter().map(|m| m.before[pos].len()).max().unwrap_or(0);
        for t in 0..mx {
            for (r, m) in maps.iter().enumerate() {
                let ch = m.before[pos].get(t).copied().unwrap_or(b'-');
                rows[r].push(ch);
            }
        }
    };
    for pos in 0..c_len {
        push_extra(&mut rows, &maps, pos);
        for r in 0..k {
            rows[r].push(maps[r].at[pos]);
        }
    }
    push_extra(&mut rows, &maps, c_len);

    let cols = rows.first().map(|r| r.len()).unwrap_or(0);
    let mut consensus = Vec::with_capacity(cols);
    let mut column_support = Vec::with_capacity(cols);
    for c in 0..cols {
        let mut counts: Vec<(u8, usize)> = Vec::new();
        let mut nongap = 0usize;
        for row in &rows {
            let ch = row.get(c).copied().unwrap_or(b'-');
            if ch == b'-' {
                continue;
            }
            nongap += 1;
            let up = ch.to_ascii_uppercase();
            if let Some(e) = counts.iter_mut().find(|(b, _)| *b == up) {
                e.1 += 1;
            } else {
                counts.push((up, 1));
            }
        }
        if nongap == 0 {
            consensus.push(b' ');
            column_support.push(0.0);
            continue;
        }
        let (top_base, top_n) = counts.iter().copied().max_by_key(|&(_, n)| n).unwrap_or((b'N', 0));
        column_support.push(top_n as f32 / nongap as f32);
        if top_n == nongap {
            consensus.push(top_base);
        } else if top_n * 2 > nongap {
            consensus.push(top_base.to_ascii_lowercase());
        } else {
            consensus.push(b' ');
        }
    }
    MultiAlignment { rows, consensus, column_support }
}

/// Aligned FASTA text for copying an alignment to the clipboard.
pub fn to_fasta(names: &[String], rows: &[Vec<u8>], cols_per_line: usize) -> String {
    let mut out = String::new();
    for (name, row) in names.iter().zip(rows.iter()) {
        out.push('>');
        out.push_str(name);
        out.push('\n');
        let s = String::from_utf8_lossy(row);
        let cpl = cols_per_line.max(10);
        let mut i = 0;
        let bytes: Vec<char> = s.chars().collect();
        while i < bytes.len() {
            let e = (i + cpl).min(bytes.len());
            out.extend(&bytes[i..e]);
            out.push('\n');
            i = e;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dnafull() -> Matrix {
        Matrix::parse("DNAFULL", MATRIX_DNAFULL).unwrap()
    }
    fn blosum62() -> Matrix {
        Matrix::parse("BLOSUM62", MATRIX_BLOSUM62).unwrap()
    }

    #[test]
    fn parses_all_bundled_matrices() {
        let d = dnafull();
        assert_eq!(d.alphabet, b"ATGCSWRYKMBVHDNU".to_vec());
        assert_eq!(d.size, 16);
        assert_eq!(d.score(b'A', b'A'), 5);
        assert_eq!(d.score(b'A', b'G'), -4);
        assert_eq!(d.score(b'G', b'A'), -4);
        assert_eq!(d.score(b'N', b'N'), -1); // N is the "unknown" letter in this file
        assert_eq!(d.score(b'U', b'T'), 5);
        let n = Matrix::parse("NUC44", MATRIX_NUC44).unwrap();
        assert_eq!(n.score(b'C', b'C'), 5);
        let b = blosum62();
        assert_eq!(b.size, 24);
        assert_eq!(b.alphabet[0], b'A');
        assert_eq!(b.score(b'W', b'W'), 11);
        assert_eq!(b.score(b'W', b'A'), -3);
        assert_eq!(b.score(b'A', b'W'), -3);
        assert_eq!(b.score(b'C', b'C'), 9);
        let pam = Matrix::parse("PAM250", MATRIX_PAM250).unwrap();
        assert_eq!(pam.size, 24);
        assert_eq!(pam.score(b'R', b'R'), 6);
        assert!(Matrix::parse("bad", "AC\n1 2").is_err(), "too few values");
        assert!(Matrix::parse("bad", "AC\n1 2 x").is_err(), "non-numeric value");
    }

    #[test]
    fn global_identical_sequences_have_no_gaps() {
        let m = dnafull();
        let p = AlignParams::default();
        let seq = b"ATGGCATTTAA";
        let r = align_pair(seq, seq, &m, &p);
        assert_eq!(r.a_aligned, seq.to_vec());
        assert_eq!(r.b_aligned, seq.to_vec());
        assert_eq!(r.gaps, 0);
        assert_eq!(r.identical, 11);
        assert_eq!(r.paired, 11);
        assert!((r.identity() - 1.0).abs() < 1e-6);
        assert_eq!(r.score, 11 * 5);
        let ml = r.match_line(&m);
        assert!(ml.iter().all(|&c| c == b'|'));
    }

    #[test]
    fn global_alignment_places_gaps_for_an_insertion() {
        let m = dnafull();
        let p = AlignParams::default();
        let a = b"ATGGCATTTAA";
        let b = b"ATGGCAGGGGCATTTAA";
        let r = align_pair(a, b, &m, &p);
        assert_eq!(r.a_aligned.len(), r.b_aligned.len());
        assert_eq!(r.paired, 11, "all 11 bases of the short sequence pair up");
        assert_eq!(r.identical, 11, "the insertion is absorbed by gaps only");
        assert_eq!(r.gaps, 6);
        // removing the gaps returns the original sequences
        let ra: Vec<u8> = r.a_aligned.iter().copied().filter(|&c| c != b'-').collect();
        let rb: Vec<u8> = r.b_aligned.iter().copied().filter(|&c| c != b'-').collect();
        assert_eq!(ra, a.to_vec());
        assert_eq!(rb, b.to_vec());
        // score = 11 matches - one gap of 6 (open 10 + 6 * extend 1)
        assert_eq!(r.score, 11 * 5 - (10 + 6));
    }

    #[test]
    fn global_alignment_reports_a_mismatch() {
        let m = dnafull();
        let p = AlignParams::default();
        let r = align_pair(b"AAAAACCCCC", b"AAAAAGCCCC", &m, &p);
        assert_eq!(r.a_aligned, b"AAAAACCCCC".to_vec());
        assert_eq!(r.paired, 10);
        assert_eq!(r.identical, 9);
        assert_eq!(r.gaps, 0);
        assert_eq!(r.score, 9 * 5 - 4);
        let ml = r.match_line(&m);
        assert_eq!(ml[5], b' ');
        assert_eq!(ml.iter().filter(|&&c| c == b'|').count(), 9);
    }

    #[test]
    fn local_alignment_finds_best_segment() {
        let m = dnafull();
        let p = AlignParams { mode: AlignMode::Local, gap_open: 10, gap_extend: 1 };
        let a = b"TTTTTTACGTACGTAAAA";
        let b = b"GGGGGACGTACGTCCCC";
        let r = align_pair(a, b, &m, &p);
        assert_eq!(r.a_aligned, b"ACGTACGT".to_vec());
        assert_eq!(r.b_aligned, b"ACGTACGT".to_vec());
        assert_eq!(r.start_a, 6);
        assert_eq!(r.start_b, 5);
        assert_eq!(r.score, 40);
        assert_eq!(r.gaps, 0);
    }

    #[test]
    fn protein_alignment_uses_blosum62() {
        let m = blosum62();
        let p = AlignParams { mode: AlignMode::Global, gap_open: 11, gap_extend: 1 };
        let a = b"MKTAYIAKQRQISFVKSHFSRQLEERLGLIEVQ";
        let r = align_pair(a, a, &m, &p);
        let expect: i32 = a.iter().map(|&c| m.score(c, c)).sum();
        assert_eq!(r.score, expect);
        assert!((r.identity() - 1.0).abs() < 1e-6);
        // a conservative substitution W<->Y keeps a positive score and is marked ':'
        let r2 = align_pair(b"WWW", b"YYY", &m, &p);
        assert_eq!(r2.a_aligned, b"WWW".to_vec());
        let ml = r2.match_line(&m);
        assert!(ml.iter().all(|&c| c == b':'), "W/Y is a conservative substitution (score 2)");
        assert_eq!(r2.score, 6);
    }

    #[test]
    fn multiple_alignment_merges_around_the_centre() {
        let m = dnafull();
        let p = AlignParams::default();
        let seqs = vec![b"ACGTACGT".to_vec(), b"ACGTTACGT".to_vec(), b"ACGTACGT".to_vec()];
        let ma = align_multiple(&seqs, &m, &p);
        assert_eq!(ma.rows.len(), 3);
        let cols = ma.cols();
        assert!(ma.rows.iter().all(|r| r.len() == cols));
        assert_eq!(cols, 9, "one gap column is inserted for the 9 bp sequence");
        for (r, orig) in ma.rows.iter().zip(seqs.iter()) {
            let ungapped: Vec<u8> = r.iter().copied().filter(|&c| c != b'-').collect();
            assert_eq!(&ungapped, orig, "gaps must not change the residues");
        }
        assert_eq!(ma.consensus.len(), cols);
        assert_eq!(ma.conserved_columns(), 8, "the eight shared columns are fully conserved");
        assert_eq!(ma.rows[0].iter().filter(|&&c| c == b'-').count(), 1);
        assert_eq!(ma.rows[1].iter().filter(|&&c| c == b'-').count(), 0);
        // the 9 bp row matches the consensus everywhere (the inserted T is the only residue there)
        assert_eq!(ma.row_identity(1), (9, 9));
        // a row with a gap at that column only scores its eight residues
        assert_eq!(ma.row_identity(0), (8, 8));
    }

    #[test]
    fn multiple_alignment_of_proteins_and_fasta_export() {
        let m = blosum62();
        let p = AlignParams { mode: AlignMode::Global, gap_open: 11, gap_extend: 1 };
        let seqs = vec![b"MKTAYIAK".to_vec(), b"MKTAYIAKQQ".to_vec(), b"MKTAYIAKQ".to_vec()];
        let ma = align_multiple(&seqs, &m, &p);
        let cols = ma.cols();
        assert_eq!(cols, 10);
        assert_eq!(ma.rows[0].iter().filter(|&&c| c == b'-').count(), 2);
        let names = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let fa = to_fasta(&names, &ma.rows, 60);
        assert!(fa.contains(">a\nMKTAYIAK--\n"));
        assert!(fa.contains(">b\nMKTAYIAKQQ\n"));
    }
}
