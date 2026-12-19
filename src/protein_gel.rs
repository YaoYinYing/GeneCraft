//! SDS-PAGE and native PAGE simulation.
//!
//! * **SDS-PAGE**: proteins are coated with SDS and separate by size; migration (Rf) is linear in
//!   log(MW) inside the resolution window of the chosen acrylamide percentage.
//! * **Native PAGE**: proteins keep their charge and shape; migration is approximated from the
//!   net charge at the running pH (pH 8.3 Tris-glycine, Bjellqvist pKa set) and the molecular
//!   mass, mobility ∝ |q| / MW^(2/3). Proteins with a positive net charge at this pH migrate
//!   toward the cathode and do not enter the gel.
//!
//! Bands are placed on a 0..1 scale (0 = top of the resolving gel, 1 = dye front).

use crate::protein_props::{clean_protein, molecular_weight, net_charge};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GelMode {
    Sds,
    Native,
}

impl GelMode {
    pub fn label(self) -> &'static str {
        match self {
            GelMode::Sds => "SDS-PAGE",
            GelMode::Native => "Native PAGE",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProteinSample {
    pub name: String,
    /// Amino-acid sequence (one-letter code).
    pub seq: String,
}

impl ProteinSample {
    pub fn new(name: &str, seq: &str) -> Self {
        ProteinSample { name: name.to_string(), seq: clean_protein(seq) }
    }
    /// Molecular weight in kDa.
    pub fn mw_kda(&self) -> f64 {
        molecular_weight(&self.seq) / 1000.0
    }
}

/// SDS-PAGE gel percentages: (label, low MW at the dye front, high MW at the top), in kDa.
pub const SDS_GELS: &[(&str, f64, f64)] = &[
    ("8 %", 40.0, 250.0),
    ("10 %", 20.0, 200.0),
    ("12 %", 12.0, 120.0),
    ("15 %", 8.0, 80.0),
    ("4–20 % gradient", 10.0, 250.0),
];

/// Default resolving gel (12 %).
pub const DEFAULT_GEL: usize = 2;

/// Running pH of the standard Tris-glycine native PAGE system.
pub const NATIVE_PH: f64 = 8.3;

/// Molecular-weight ladders: (name, marker sizes in kDa, largest first).
pub const LADDERS: &[(&str, &[f64])] = &[
    ("PageRuler Plus (10–250 kDa)", &[250.0, 130.0, 100.0, 70.0, 55.0, 35.0, 25.0, 15.0, 10.0]),
    ("Broad range (6.5–212 kDa)", &[212.0, 116.0, 97.0, 66.0, 55.0, 45.0, 36.0, 29.0, 24.0, 20.0, 14.2, 6.5]),
    ("Low range (6.5–97 kDa)", &[97.0, 66.4, 45.0, 31.0, 21.5, 14.4, 6.5]),
];

#[derive(Clone, Debug, PartialEq)]
pub struct GelBand {
    /// 0 = ladder lane (when a ladder is shown), then one lane per sample.
    pub lane: usize,
    /// 0 = top of the resolving gel, 1 = dye front.
    pub rf: f64,
    /// Molecular mass in kDa (theoretical for samples, marker size for ladder bands).
    pub mw_kda: f64,
    pub label: String,
    pub ladder: bool,
    /// Net charge at the running pH (native PAGE only; 0 for SDS-PAGE).
    pub net_charge: f64,
    /// Native PAGE: the protein is positively charged at this pH and would run the other way.
    pub reversed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GelSim {
    pub mode: GelMode,
    /// Conditions line shown under the gel ("12 %" or "pH 8.3").
    pub conditions: String,
    /// Lane captions, in lane order.
    pub lanes: Vec<String>,
    pub ladder_name: String,
    pub bands: Vec<GelBand>,
    pub notes: Vec<String>,
}

fn marker_label(mw: f64) -> String {
    if mw >= 100.0 {
        format!("{:.0}", mw)
    } else if mw >= 10.0 {
        format!("{:.0}", mw)
    } else {
        format!("{:.1}", mw)
    }
}

/// Rf of a protein of `mw_kda` on an SDS gel whose window is `lo..hi` kDa (log-linear).
pub fn sds_rf(mw_kda: f64, lo: f64, hi: f64) -> f64 {
    if mw_kda <= 0.0 || lo <= 0.0 || hi <= lo {
        return 0.5;
    }
    let (l, llo, lhi) = (mw_kda.log10(), lo.log10(), hi.log10());
    let rf = 0.06 + 0.90 * (lhi - l) / (lhi - llo);
    rf.clamp(0.03, 0.985)
}

/// Apparent molecular mass (kDa) of a band at `rf` on an SDS gel with window `lo..hi`.
pub fn sds_mw_from_rf(rf: f64, lo: f64, hi: f64) -> f64 {
    let frac = (rf.clamp(0.03, 0.985) - 0.06) / 0.90;
    10f64.powf(hi.log10() - frac * (hi.log10() - lo.log10()))
}

/// Native mobility (arbitrary units, positive toward the anode): −q / MW^(2/3).
pub fn native_mobility(seq: &str, ph: f64) -> f64 {
    let mw = molecular_weight(seq) / 1000.0;
    if mw <= 0.0 {
        return 0.0;
    }
    -net_charge(seq, ph) / mw.powf(2.0 / 3.0)
}

/// Simulate an SDS-PAGE gel.
pub fn simulate_sds(samples: &[ProteinSample], gel_idx: usize, ladder: Option<usize>) -> GelSim {
    let (label, lo, hi) = SDS_GELS.get(gel_idx).copied().unwrap_or(SDS_GELS[DEFAULT_GEL]);
    let ladder = ladder.and_then(|i| LADDERS.get(i));
    let mut lanes: Vec<String> = Vec::new();
    let mut bands: Vec<GelBand> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let base = if ladder.is_some() {
        lanes.push("Ladder".to_string());
        1usize
    } else {
        0usize
    };
    if let Some((_, markers)) = ladder {
        for &m in markers.iter() {
            bands.push(GelBand { lane: 0, rf: sds_rf(m, lo, hi), mw_kda: m, label: marker_label(m), ladder: true, net_charge: 0.0, reversed: false });
        }
    }
    for (k, s) in samples.iter().enumerate() {
        let mw = s.mw_kda();
        lanes.push(s.name.clone());
        let rf = sds_rf(mw, lo, hi);
        if mw > 0.0 && rf <= 0.05 {
            notes.push(format!("{} ({} kDa) is larger than the {} window ({}–{} kDa) and barely enters the gel.", s.name, marker_label(mw), label, marker_label(lo), marker_label(hi)));
        } else if mw > 0.0 && rf >= 0.975 {
            notes.push(format!("{} ({} kDa) is smaller than the {} window ({}–{} kDa) and runs at the dye front.", s.name, marker_label(mw), label, marker_label(lo), marker_label(hi)));
        }
        bands.push(GelBand { lane: base + k, rf, mw_kda: mw, label: marker_label(mw), ladder: false, net_charge: 0.0, reversed: false });
    }
    GelSim { mode: GelMode::Sds, conditions: label.to_string(), lanes, ladder_name: ladder.map(|(n, _)| n.to_string()).unwrap_or_default(), bands, notes }
}

/// Simulate a native PAGE gel at running pH `ph`.
pub fn simulate_native(samples: &[ProteinSample], ph: f64, ladder: Option<usize>) -> GelSim {
    let ladder = ladder.and_then(|i| LADDERS.get(i));
    let mut lanes: Vec<String> = Vec::new();
    let base = if ladder.is_some() {
        lanes.push("Ladder".to_string());
        1usize
    } else {
        0usize
    };
    for s in samples {
        lanes.push(s.name.clone());
    }
    // collect mobilities (positive = toward the anode / bottom)
    let mut mob: Vec<(usize, f64, f64, f64, bool, String, bool)> = Vec::new(); // (lane, mobility, mw, q, ladder, label, reversed)
    if let Some((_, markers)) = ladder {
        for &m in markers.iter() {
            mob.push((0, 1.0 / m.powf(2.0 / 3.0), m, 0.0, true, marker_label(m), false));
        }
    }
    let mut notes: Vec<String> = Vec::new();
    for (k, s) in samples.iter().enumerate() {
        let mw = s.mw_kda();
        let q = net_charge(&s.seq, ph);
        let mu = native_mobility(&s.seq, ph);
        let reversed = mu <= 0.0;
        if reversed {
            notes.push(format!(
                "{} has a net charge of {:+.1} at pH {}: it migrates toward the cathode and does not enter the resolving gel.",
                s.name, q, ph
            ));
        }
        mob.push((base + k, mu, mw, q, false, marker_label(mw), reversed));
    }
    let max_mu = mob.iter().map(|m| m.1).filter(|v| *v > 0.0).fold(0.0f64, f64::max).max(1e-9);
    let scale = 0.90 / max_mu;
    let bands: Vec<GelBand> = mob
        .into_iter()
        .map(|(lane, mu, mw, q, ladder, label, reversed)| GelBand {
            lane,
            rf: if reversed { 0.02 } else { (mu * scale).clamp(0.03, 0.985) },
            mw_kda: mw,
            label,
            ladder,
            net_charge: q,
            reversed,
        })
        .collect();
    GelSim { mode: GelMode::Native, conditions: format!("pH {}", ph), lanes, ladder_name: ladder.map(|(n, _)| n.to_string()).unwrap_or_default(), bands, notes }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poly(aa: &str, n: usize) -> ProteinSample {
        ProteinSample::new(aa, &aa.repeat(n))
    }

    #[test]
    fn sds_gel_separates_by_size_and_inverts_cleanly() {
        let (_, lo, hi) = SDS_GELS[DEFAULT_GEL];
        for mw in [15.0, 30.0, 55.0, 100.0] {
            let back = sds_mw_from_rf(sds_rf(mw, lo, hi), lo, hi);
            assert!((back - mw).abs() / mw < 0.02, "mw {} back {}", mw, back);
        }
        // poly-G: ~57 Da per residue → 1000 aa ≈ 57 kDa, 2000 aa ≈ 114 kDa, 100 aa ≈ 5.7 kDa
        let big = poly("G", 2000);
        let mid = poly("G", 1000);
        let small = poly("G", 100);
        let ladder = LADDERS[0].1;
        let sim = simulate_sds(&[big.clone(), mid.clone(), small.clone()], DEFAULT_GEL, Some(0));
        assert_eq!(sim.lanes.len(), 4);
        assert_eq!(sim.lanes[0], "Ladder");
        assert_eq!(sim.lanes[1], big.name);
        assert_eq!(sim.ladder_name, LADDERS[0].0);
        let rf = |lane: usize| sim.bands.iter().find(|b| b.lane == lane && !b.ladder).unwrap().rf;
        assert!(rf(1) < rf(2) && rf(2) < rf(3), "big {} mid {} small {}", rf(1), rf(2), rf(3));
        assert_eq!(sim.bands.iter().filter(|b| b.ladder).count(), ladder.len());
        assert!(sim.bands.iter().filter(|b| b.ladder).all(|b| b.lane == 0 && b.rf > 0.0 && b.rf < 1.0));
        // no ladder → sample lanes start at 0
        let sim2 = simulate_sds(&[mid.clone()], 1, None);
        assert_eq!(sim2.lanes, vec![mid.name.clone()]);
        assert!(sim2.bands.iter().all(|b| b.lane == 0 && !b.ladder));
        // a protein far above the window gets a note
        let tiny = poly("G", 10);
        let sim3 = simulate_sds(&[tiny], 3, None); // 15 %: 8–80 kDa; 10 residues ≈ 0.6 kDa
        assert!(!sim3.notes.is_empty(), "expected an out-of-range note");
        assert!(sim3.notes[0].contains("dye front"), "{:?}", sim3.notes);
    }

    #[test]
    fn native_gel_orders_by_charge_density_and_flags_cations() {
        // at pH 8.3: poly-E is strongly acidic, poly-A/G neutral, poly-K basic
        let acidic = poly("E", 30);
        let neutral = poly("G", 30);
        let basic = poly("K", 30);
        let sim = simulate_native(&[acidic.clone(), neutral.clone(), basic.clone()], NATIVE_PH, None);
        let band = |i: usize| sim.bands.iter().find(|b| b.lane == i).unwrap().clone();
        assert!(!band(0).reversed && !band(1).reversed, "{:?}", sim.bands);
        assert!(band(2).reversed, "poly-K should be flagged as migrating to the cathode");
        assert!(band(0).net_charge < -10.0 && band(1).net_charge.abs() < 1.0 && band(2).net_charge > 10.0);
        assert!(band(0).rf > band(1).rf, "acidic {} should run further than neutral {}", band(0).rf, band(1).rf);
        assert!(sim.notes.iter().any(|n| n.contains("cathode")), "{:?}", sim.notes);
        // with a ladder the sample lanes shift by one
        let sim2 = simulate_native(&[acidic.clone()], NATIVE_PH, Some(1));
        assert_eq!(sim2.lanes[0], "Ladder");
        assert_eq!(sim2.ladder_name, LADDERS[1].0);
        assert!(sim2.bands.iter().filter(|b| b.ladder).all(|b| b.lane == 0));
        assert!(sim2.bands.iter().any(|b| !b.ladder && b.lane == 1));
        // same size, more charge → further: poly-D vs poly-E at pH 8.3 (E slightly less charged)
        let d = poly("D", 30);
        let sim3 = simulate_native(&[d.clone(), acidic.clone()], NATIVE_PH, None);
        let rf_d = sim3.bands.iter().find(|b| b.lane == 0).unwrap().rf;
        let rf_e = sim3.bands.iter().find(|b| b.lane == 1).unwrap().rf;
        assert!(rf_d > rf_e, "poly-D {} vs poly-E {}", rf_d, rf_e);
    }

    #[test]
    fn ladder_labels_are_compact() {
        assert_eq!(marker_label(250.0), "250");
        assert_eq!(marker_label(14.2), "14");
        assert_eq!(marker_label(6.5), "6.5");
        assert_eq!(ProteinSample::new("x", "ac def*").seq, "ACDEF");
        assert_eq!(GelMode::Sds.label(), "SDS-PAGE");
    }
}
