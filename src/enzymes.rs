//! Restriction enzyme database, site finding and cut geometry.

use crate::sequtil::{find_iupac, iupac_base_matches, revcomp};

#[derive(Clone, Copy, Debug)]
pub struct Enzyme {
    pub name: &'static str,
    /// Recognition sequence on the top strand (IUPAC codes allowed).
    pub site: &'static str,
    /// Top-strand cut offset: number of bases from the start of the recognition site to the cut.
    /// Negative values count from the end of the site.
    pub top: i32,
    /// Bottom-strand cut offset, measured the same way (on the top-strand coordinate).
    pub bottom: i32,
}

impl Enzyme {
    pub fn site_len(&self) -> usize {
        self.site.len()
    }
    pub fn top_offset(&self) -> i32 {
        if self.top < 0 {
            self.site.len() as i32 + self.top
        } else {
            self.top
        }
    }
    pub fn bottom_offset(&self) -> i32 {
        if self.bottom < 0 {
            self.site.len() as i32 + self.bottom
        } else {
            self.bottom
        }
    }
    pub fn is_blunt(&self) -> bool {
        self.top_offset() == self.bottom_offset()
    }
    pub fn is_five_prime(&self) -> bool {
        self.top_offset() < self.bottom_offset()
    }
    pub fn is_three_prime(&self) -> bool {
        self.top_offset() > self.bottom_offset()
    }
    /// Overhang length in bases (0 for blunt cut).
    pub fn overhang_len(&self) -> usize {
        (self.top_offset() - self.bottom_offset()).unsigned_abs() as usize
    }
    /// True if the enzyme cuts outside its recognition sequence (Type IIS style).
    pub fn is_type_iis(&self) -> bool {
        let l = self.site_len() as i32;
        self.top_offset() > l || self.bottom_offset() > l || self.top_offset() < 0 || self.bottom_offset() < 0
    }
    /// Human readable cut pattern, e.g. "G^AATTC" or "GGTCTC(1/5)".
    pub fn cut_pattern(&self) -> String {
        let l = self.site_len();
        let t = self.top_offset();
        let b = self.bottom_offset();
        if t >= 0 && t <= l as i32 && b >= 0 && b <= l as i32 && t != b {
            let hi = t.max(b) as usize;
            let lo = t.min(b) as usize;
            if t < b {
                // 5' overhang: top cut is the lower position
                format!("{}^({})", &self.site[..lo], &self.site[lo..hi])
            } else {
                format!("{}_({})", &self.site[..hi], &self.site[lo..hi])
            }
        } else if t == b {
            if t >= 0 && t <= l as i32 {
                format!("{}^{}", &self.site[..t as usize], &self.site[t as usize..])
            } else {
                format!("{}({}/{})", self.site, t, b)
            }
        } else {
            format!("{}({}/{})", self.site, t, b)
        }
    }
    pub fn overhang_description(&self) -> &'static str {
        if self.is_blunt() {
            "Blunt"
        } else if self.is_five_prime() {
            "5' overhang"
        } else {
            "3' overhang"
        }
    }
}

/// Restriction enzyme table. Cut offsets follow the standard REBASE convention:
/// e.g. EcoRI G^AATTC -> site "GAATTC", top 1, bottom 5.
pub static ENZYMES: &[Enzyme] = &[
    // ---- Common 6+ bp cutters ----
    Enzyme { name: "EcoRI", site: "GAATTC", top: 1, bottom: 5 },
    Enzyme { name: "BamHI", site: "GGATCC", top: 1, bottom: 5 },
    Enzyme { name: "HindIII", site: "AAGCTT", top: 1, bottom: 5 },
    Enzyme { name: "XhoI", site: "CTCGAG", top: 1, bottom: 5 },
    Enzyme { name: "SalI", site: "GTCGAC", top: 1, bottom: 5 },
    Enzyme { name: "PstI", site: "CTGCAG", top: 5, bottom: 1 },
    Enzyme { name: "KpnI", site: "GGTACC", top: 5, bottom: 1 },
    Enzyme { name: "Acc65I", site: "GGTACC", top: 1, bottom: 5 },
    Enzyme { name: "SacI", site: "GAGCTC", top: 5, bottom: 1 },
    Enzyme { name: "Eco53kI", site: "GAGCTC", top: 3, bottom: 3 },
    Enzyme { name: "SmaI", site: "CCCGGG", top: 3, bottom: 3 },
    Enzyme { name: "XmaI", site: "CCCGGG", top: 1, bottom: 5 },
    Enzyme { name: "XbaI", site: "TCTAGA", top: 1, bottom: 5 },
    Enzyme { name: "SpeI", site: "ACTAGT", top: 1, bottom: 5 },
    Enzyme { name: "NheI", site: "GCTAGC", top: 1, bottom: 5 },
    Enzyme { name: "NotI", site: "GCGGCCGC", top: 2, bottom: 6 },
    Enzyme { name: "BglII", site: "AGATCT", top: 1, bottom: 5 },
    Enzyme { name: "NcoI", site: "CCATGG", top: 1, bottom: 5 },
    Enzyme { name: "NdeI", site: "CATATG", top: 2, bottom: 4 },
    Enzyme { name: "EcoRV", site: "GATATC", top: 3, bottom: 3 },
    Enzyme { name: "PvuII", site: "CAGCTG", top: 3, bottom: 3 },
    Enzyme { name: "ClaI", site: "ATCGAT", top: 2, bottom: 4 },
    Enzyme { name: "BspDI", site: "ATCGAT", top: 2, bottom: 4 },
    Enzyme { name: "SphI", site: "GCATGC", top: 5, bottom: 1 },
    Enzyme { name: "ApaI", site: "GGGCCC", top: 5, bottom: 1 },
    Enzyme { name: "PspOMI", site: "GGGCCC", top: 1, bottom: 5 },
    Enzyme { name: "AatII", site: "GACGTC", top: 5, bottom: 1 },
    Enzyme { name: "ZraI", site: "GACGTC", top: 3, bottom: 3 },
    Enzyme { name: "AvrII", site: "CCTAGG", top: 1, bottom: 5 },
    Enzyme { name: "MluI", site: "ACGCGT", top: 1, bottom: 5 },
    Enzyme { name: "AgeI", site: "ACCGGT", top: 1, bottom: 5 },
    Enzyme { name: "FseI", site: "GGCCGGCC", top: 6, bottom: 2 },
    Enzyme { name: "AsiSI", site: "GCGATCGC", top: 5, bottom: 1 },
    Enzyme { name: "NruI", site: "TCGCGA", top: 3, bottom: 3 },
    Enzyme { name: "BstBI", site: "TTCGAA", top: 2, bottom: 4 },
    Enzyme { name: "AflII", site: "CTTAAG", top: 1, bottom: 5 },
    Enzyme { name: "AflIII", site: "ACRYGT", top: 1, bottom: 5 },
    Enzyme { name: "SbfI", site: "CCTGCAGG", top: 6, bottom: 2 },
    Enzyme { name: "AscI", site: "GGCGCGCC", top: 2, bottom: 6 },
    Enzyme { name: "PacI", site: "TTAATTAA", top: 5, bottom: 3 },
    Enzyme { name: "PmeI", site: "GTTTAAAC", top: 4, bottom: 4 },
    Enzyme { name: "FspI", site: "TGCGCA", top: 3, bottom: 3 },
    Enzyme { name: "SwaI", site: "ATTTAAAT", top: 4, bottom: 4 },
    Enzyme { name: "SnaBI", site: "TACGTA", top: 3, bottom: 3 },
    Enzyme { name: "StuI", site: "AGGCCT", top: 3, bottom: 3 },
    Enzyme { name: "PmlI", site: "CACGTG", top: 3, bottom: 3 },
    Enzyme { name: "BstZ17I", site: "GTATAC", top: 3, bottom: 3 },
    Enzyme { name: "ScaI", site: "AGTACT", top: 3, bottom: 3 },
    Enzyme { name: "DraI", site: "TTTAAA", top: 3, bottom: 3 },
    Enzyme { name: "SspI", site: "AATATT", top: 3, bottom: 3 },
    Enzyme { name: "HpaI", site: "GTTAAC", top: 3, bottom: 3 },
    Enzyme { name: "MfeI", site: "CAATTG", top: 1, bottom: 5 },
    Enzyme { name: "BspEI", site: "TCCGGA", top: 1, bottom: 5 },
    Enzyme { name: "BsrGI", site: "TGTACA", top: 1, bottom: 5 },
    Enzyme { name: "BstEII", site: "GGTNACC", top: 1, bottom: 6 },
    Enzyme { name: "EagI", site: "CGGCCG", top: 1, bottom: 5 },
    Enzyme { name: "BsiWI", site: "CGTACG", top: 1, bottom: 5 },
    Enzyme { name: "BspHI", site: "TCATGA", top: 1, bottom: 5 },
    Enzyme { name: "PciI", site: "ACATGT", top: 1, bottom: 5 },
    Enzyme { name: "ApoI", site: "RAATTY", top: 1, bottom: 5 },
    Enzyme { name: "BclI", site: "TGATCA", top: 1, bottom: 5 },
    Enzyme { name: "BstYI", site: "RGATCY", top: 1, bottom: 5 },
    Enzyme { name: "NsiI", site: "ATGCAT", top: 5, bottom: 1 },
    Enzyme { name: "SfiI", site: "GGCCNNNNNGGCC", top: 8, bottom: 13 },
    Enzyme { name: "BssHII", site: "GCGCGC", top: 1, bottom: 5 },
    Enzyme { name: "KasI", site: "GGCGCC", top: 1, bottom: 5 },
    Enzyme { name: "NarI", site: "GGCGCC", top: 2, bottom: 4 },
    Enzyme { name: "SgrAI", site: "CRCCGGYG", top: 2, bottom: 6 },
    Enzyme { name: "PvuI", site: "CGATCG", top: 4, bottom: 2 },
    Enzyme { name: "BsaAI", site: "YACGTR", top: 3, bottom: 3 },
    Enzyme { name: "HincII", site: "GTYRAC", top: 3, bottom: 3 },
    Enzyme { name: "BanII", site: "GRGCYC", top: 5, bottom: 1 },
    Enzyme { name: "BmgBI", site: "CACGTC", top: 3, bottom: 3 },
    Enzyme { name: "HaeII", site: "RGCGCY", top: 5, bottom: 1 },
    Enzyme { name: "Bsu36I", site: "CCTNAGG", top: 2, bottom: 5 },
    Enzyme { name: "BstAPI", site: "GCANNNNNTGC", top: 7, bottom: 4 },
    Enzyme { name: "AlwNI", site: "CAGNNNCTG", top: 6, bottom: 3 },
    Enzyme { name: "PflMI", site: "CCANNNNNTGG", top: 7, bottom: 4 },
    Enzyme { name: "BglI", site: "GCCNNNNNGGC", top: 7, bottom: 4 },
    Enzyme { name: "DrdI", site: "GACNNNNNNGTC", top: 7, bottom: 5 },
    Enzyme { name: "EcoO109I", site: "RGGNCCY", top: 5, bottom: 1 },
    Enzyme { name: "AhdI", site: "GACNNNNNGTC", top: 6, bottom: 5 },
    Enzyme { name: "BstXI", site: "CCANNNNNNTGG", top: 8, bottom: 6 },
    // ---- Type IIS enzymes ----
    Enzyme { name: "BsaI", site: "GGTCTC", top: 7, bottom: 11 },
    Enzyme { name: "BsmBI", site: "CGTCTC", top: 7, bottom: 11 },
    Enzyme { name: "Esp3I", site: "CGTCTC", top: 7, bottom: 11 },
    Enzyme { name: "BbsI", site: "GAAGAC", top: 8, bottom: 12 },
    Enzyme { name: "SapI", site: "GCTCTTC", top: 8, bottom: 11 },
    Enzyme { name: "BspQI", site: "GCTCTTC", top: 8, bottom: 11 },
    Enzyme { name: "PaqCI", site: "CACCTGC", top: 11, bottom: 15 },
    Enzyme { name: "AarI", site: "CACCTGC", top: 11, bottom: 15 },
    Enzyme { name: "BtgZI", site: "GCGATG", top: 16, bottom: 20 },
    Enzyme { name: "BsmI", site: "GAATGC", top: 7, bottom: 5 },
    Enzyme { name: "BsrDI", site: "GCAATG", top: 8, bottom: 6 },
    Enzyme { name: "BtsI", site: "GCAGTG", top: 8, bottom: 6 },
    Enzyme { name: "BspMI", site: "ACCTGC", top: 10, bottom: 14 },
    Enzyme { name: "BfuAI", site: "ACCTGC", top: 10, bottom: 14 },
    Enzyme { name: "FokI", site: "GGATG", top: 14, bottom: 18 },
    Enzyme { name: "MlyI", site: "GAGTC", top: 10, bottom: 10 },
    Enzyme { name: "BseRI", site: "GAGGAG", top: 16, bottom: 14 },
    Enzyme { name: "BsmFI", site: "GGGAC", top: 15, bottom: 19 },
    Enzyme { name: "EciI", site: "GGCGGA", top: 11, bottom: 9 },
    // ---- Common 4/5 bp cutters ----
    Enzyme { name: "HpaII", site: "CCGG", top: 1, bottom: 3 },
    Enzyme { name: "MspI", site: "CCGG", top: 1, bottom: 3 },
    Enzyme { name: "MboI", site: "GATC", top: 0, bottom: 4 },
    Enzyme { name: "Sau3AI", site: "GATC", top: 0, bottom: 4 },
    Enzyme { name: "DpnII", site: "GATC", top: 0, bottom: 4 },
    Enzyme { name: "TaqI", site: "TCGA", top: 1, bottom: 3 },
    Enzyme { name: "HhaI", site: "GCGC", top: 3, bottom: 1 },
    Enzyme { name: "AluI", site: "AGCT", top: 2, bottom: 2 },
    Enzyme { name: "RsaI", site: "GTAC", top: 2, bottom: 2 },
    Enzyme { name: "HaeIII", site: "GGCC", top: 2, bottom: 2 },
    Enzyme { name: "MseI", site: "TTAA", top: 1, bottom: 3 },
    Enzyme { name: "NlaIII", site: "CATG", top: 4, bottom: 0 },
    Enzyme { name: "BfaI", site: "CTAG", top: 1, bottom: 3 },
    Enzyme { name: "DpnI", site: "GATC", top: 2, bottom: 2 },
    Enzyme { name: "CviQI", site: "GTAC", top: 1, bottom: 3 },
    Enzyme { name: "HinP1I", site: "GCGC", top: 1, bottom: 3 },
    Enzyme { name: "MspA1I", site: "CMGCKG", top: 3, bottom: 3 },
    Enzyme { name: "HpyCH4IV", site: "ACGT", top: 1, bottom: 3 },
    Enzyme { name: "AseI", site: "ATTAAT", top: 2, bottom: 4 },
    Enzyme { name: "DdeI", site: "CTNAG", top: 1, bottom: 4 },
    Enzyme { name: "HinfI", site: "GANTC", top: 1, bottom: 5 },
    Enzyme { name: "MboII", site: "GAAGA", top: 13, bottom: 12 },
    Enzyme { name: "Tsp45I", site: "GTSAC", top: 1, bottom: 5 },
];

pub fn enzyme_by_name(name: &str) -> Option<&'static Enzyme> {
    let n = name.trim();
    ENZYMES.iter().find(|e| e.name.eq_ignore_ascii_case(n))
}

/// Reverse complement of an IUPAC pattern.
pub fn revcomp_iupac(p: &str) -> String {
    let bytes: Vec<u8> = p.bytes().collect();
    let rc = revcomp(&bytes);
    String::from_utf8(rc).unwrap_or_default()
}

fn pattern_is_palindromic(site: &str) -> bool {
    revcomp_iupac(site) == site.to_ascii_uppercase()
}

/// A single restriction site occurrence on the sequence.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteHit {
    pub enzyme: &'static str,
    /// 0-based position of the first base of the recognition site on the top strand
    pub pos: usize,
    /// true when the recognition site was found on the bottom strand (reverse orientation)
    pub reverse: bool,
    /// top-strand cut coordinate (0-based; wrapped into 0..len on circular molecules)
    pub top_cut: i64,
    /// bottom-strand cut coordinate in top-strand coordinates
    pub bottom_cut: i64,
    /// bottom cut minus top cut before wrapping: >0 five-prime overhang, <0 three-prime, 0 blunt
    pub delta: i64,
    /// overhang sequence (top-strand basis) for this cut
    pub overhang: String,
}

fn oh_slice(seq: &[u8], start_raw: i64, len: usize, circular: bool) -> String {
    let n = seq.len() as i64;
    if n == 0 || len == 0 {
        return String::new();
    }
    let mut out = Vec::with_capacity(len);
    for k in 0..len {
        let idx = if circular {
            (start_raw + k as i64).rem_euclid(n) as usize
        } else {
            let p = start_raw + k as i64;
            if p < 0 || p >= n {
                continue;
            }
            p as usize
        };
        out.push(seq[idx].to_ascii_uppercase());
    }
    String::from_utf8(out).unwrap_or_default()
}

impl SiteHit {
    /// 5'->3' overhang sequence (top-strand basis) for this cut.
    pub fn overhang_seq(&self, _seq: &[u8], _circular: bool) -> String {
        self.overhang.clone()
    }
    pub fn is_blunt(&self) -> bool {
        self.delta == 0
    }
    pub fn is_five_prime(&self) -> bool {
        self.delta > 0
    }
    pub fn is_three_prime(&self) -> bool {
        self.delta < 0
    }
    pub fn cut_type(&self) -> &'static str {
        if self.delta == 0 {
            "blunt"
        } else if self.delta > 0 {
            "5' overhang"
        } else {
            "3' overhang"
        }
    }
}

/// Find all recognition sites of `enz` on `seq`.
pub fn find_sites(seq: &[u8], enz: &Enzyme, circular: bool) -> Vec<SiteHit> {
    let mut out = Vec::new();
    let n = seq.len() as i64;
    if seq.is_empty() {
        return out;
    }
    let site = enz.site.as_bytes();
    let rev = pattern_is_palindromic(enz.site);
    let mut push_hit = |pos: usize, reverse: bool, t_raw: i64, b_raw: i64| {
        let delta = b_raw - t_raw;
        let len = delta.unsigned_abs() as usize;
        let a_raw = t_raw.min(b_raw);
        let overhang = oh_slice(seq, a_raw, len, circular);
        let (t, b) = if circular {
            (t_raw.rem_euclid(n), b_raw.rem_euclid(n))
        } else {
            (t_raw, b_raw)
        };
        out.push(SiteHit {
            enzyme: enz.name,
            pos,
            reverse,
            top_cut: t,
            bottom_cut: b,
            delta,
            overhang,
        });
    };
    for pos in find_iupac(seq, site, circular) {
        let t = pos as i64 + enz.top_offset() as i64;
        let b = pos as i64 + enz.bottom_offset() as i64;
        push_hit(pos, false, t, b);
    }
    if !rev {
        let rc_site: String = revcomp_iupac(enz.site);
        let l = enz.site.len() as i64;
        for pos in find_iupac(seq, rc_site.as_bytes(), circular) {
            let t = pos as i64 + (l - enz.bottom_offset() as i64);
            let b = pos as i64 + (l - enz.top_offset() as i64);
            push_hit(pos, true, t, b);
        }
    }
    out.sort_by_key(|h| (h.pos, h.reverse));
    out.dedup_by_key(|h| (h.top_cut, h.bottom_cut, h.pos));
    out
}

/// Summary of one enzyme against a sequence.
#[derive(Clone, Debug)]
pub struct EnzymeRow {
    pub enz: &'static Enzyme,
    pub sites: Vec<SiteHit>,
}

impl EnzymeRow {
    pub fn count(&self) -> usize {
        self.sites.len()
    }
    pub fn positions_text(&self) -> String {
        self.sites
            .iter()
            .map(|s| (s.pos + 1).to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Evaluate every enzyme in the database against a sequence.
pub fn analyze_all(seq: &[u8], circular: bool) -> Vec<EnzymeRow> {
    ENZYMES
        .iter()
        .map(|e| EnzymeRow {
            enz: e,
            sites: find_sites(seq, e, circular),
        })
        .collect()
}

pub const ENZYME_SETS: &[&str] = &[
    "Unique 6+ Cutters",
    "Unique Cutters",
    "Unique 8+ Cutters",
    "Noncutters",
    "6+ Cutters",
    "Type IIS Enzymes",
    "All Enzymes",
];

/// Filter analyzed rows by named set.
pub fn filter_rows(rows: &[EnzymeRow], set: &str) -> Vec<EnzymeRow> {
    rows.iter()
        .filter(|r| {
            let n = r.sites.len();
            let l = r.enz.site_len();
            match set {
                "Unique 6+ Cutters" => l >= 6 && n == 1,
                "Unique Cutters" => n == 1,
                "Unique 8+ Cutters" => l >= 8 && n == 1,
                "Noncutters" => n == 0,
                "6+ Cutters" => l >= 6 && n >= 1,
                "Type IIS Enzymes" => r.enz.is_type_iis(),
                _ => true,
            }
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ecoRI_cuts_puc19_once() {
        let seq = b"AAAAGAATTCAAAA";
        let e = enzyme_by_name("EcoRI").unwrap();
        let hits = find_sites(seq, e, false);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].pos, 4);
        assert_eq!(hits[0].top_cut, 5);
        assert_eq!(hits[0].bottom_cut, 9);
        assert_eq!(hits[0].overhang_seq(seq, false), "AATT");
    }

    #[test]
    fn bsaI_reverse_cuts() {
        // GAGACC on top strand = reverse orientation BsaI site: cuts 5/1 bases upstream
        let seq = b"AAAAGAGACCGGGGGG";
        let e = enzyme_by_name("BsaI").unwrap();
        let hits = find_sites(seq, e, false);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].reverse);
        // site at 4..10 ; top cut = 4 + (6-11) = -1 ; bottom = 4 + (6-7) = 3
        assert_eq!(hits[0].top_cut, -1);
        assert_eq!(hits[0].bottom_cut, 3);
    }

    #[test]
    fn palindromic_single_hit() {
        let seq = b"GGATCC";
        let e = enzyme_by_name("BamHI").unwrap();
        assert_eq!(find_sites(seq, e, false).len(), 1);
        let e2 = enzyme_by_name("EcoRV").unwrap();
        assert_eq!(find_sites(b"GATATC", e2, false).len(), 1);
        let e3 = enzyme_by_name("HincII").unwrap();
        assert_eq!(find_sites(b"GTCAAC", e3, false).len(), 1);
        assert!(pattern_is_palindromic("GTYRAC"));
    }

    #[test]
    fn circular_site_wraps() {
        // GAATTC wrapping origin: "AATTC" + "G" at start
        let seq = b"GAATTCAAAA"; // no wrap, at 0
        let e = enzyme_by_name("EcoRI").unwrap();
        assert_eq!(find_sites(seq, e, true).len(), 1);
        let seq2 = b"ATTCAAAAGA"; // "GA" at 8, "ATTC" at 0 -> GAATTC wrapping
        let hits = find_sites(seq2, e, true);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].pos, 8);
        assert_eq!(hits[0].top_cut, 9);
        assert_eq!(hits[0].bottom_cut, 3);
        assert_eq!(hits[0].overhang_seq(seq2, true), "AATT");
    }
}
