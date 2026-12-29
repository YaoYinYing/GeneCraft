//! Bench reaction recipes: the volumes to pipette for a PCR master mix, a ligation and an
//! agarose gel.
//!
//! Standard molecular-biology bench arithmetic:
//!
//! * **PCR**, per reaction of `V` µL: 10× PCR buffer `V/10` (1× final), dNTP mix (10 mM each)
//!   `V/50` (0.2 mM each final), each primer (10 µM) `V/25` (0.4 µM final), polymerase (5 U/µL)
//!   `V/100` (1.25 U per 25 µL), nuclease-free water to volume; the template DNA (1 µL) is added
//!   to each tube by itself. A master mix is prepared for all reactions plus the chosen overage.
//! * **Ligation**, per reaction of `V` µL: 10× T4 DNA ligase buffer `V/10`, T4 DNA ligase
//!   (400 U/µL) 1 µL, vector and insert DNA at the chosen insert : vector molar ratio,
//!   water to volume. With 1 bp of double-stranded DNA taken as 660 g/mol,
//!   `pmol = ng × 1000 / (bp × 660)` and `insert ng = vector ng × ratio × insert bp / vector bp`.
//! * **Agarose gel**, per gel of `V` mL at `p` % (w/v): `p × V / 100` g agarose dissolved in
//!   `V` mL of 1× buffer (`V / dilution` mL of stock, water to `V` mL), ethidium bromide at
//!   0.5 µg/mL final from a 10 mg/mL stock (0.05 µL per mL of gel), 6× loading buffer at 0.20
//!   volumes of the sample and 1–5 V/cm between the electrodes. The agarose percentage is read
//!   from the fragment sizes (Sambrook & Russell, Molecular Cloning, 3rd ed., Table 5-5).

/// Average molar mass of one base pair of double-stranded DNA, g/mol.
pub const BP_MW: f64 = 660.0;
/// Template DNA added to each PCR tube, µL.
pub const TEMPLATE_UL: f64 = 1.0;
/// T4 DNA ligase (400 U/µL) per ligation, µL.
pub const LIGASE_UL: f64 = 1.0;

/// Picomoles of DNA in `ng` of a fragment `bp` base pairs long.
pub fn pmol_of(ng: f64, bp: usize) -> f64 {
    if bp == 0 {
        0.0
    } else {
        ng * 1000.0 / (bp as f64 * BP_MW)
    }
}

fn round_to(x: f64, decimals: i32) -> f64 {
    let f = 10f64.powi(decimals);
    (x * f).round() / f
}

/// Round up to the next 0.1 µL, so a mix always holds at least the calculated volume.
fn round_up_tenth(x: f64) -> f64 {
    ((x * 10.0) - 1e-9).ceil() / 10.0
}

/// A volume string: three decimals below 0.1 µL (`0.085`), otherwise at most two, no trailing
/// zeros (`2.5`, `0.25`, `18.75`).
pub fn fmt_ul(v: f64) -> String {
    let d = if v != 0.0 && v.abs() < 0.1 { 3 } else { 2 };
    let s = format!("{:.prec$}", v, prec = d);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

/// A pmol amount: four decimals for amounts below 1 pmol, otherwise two.
pub fn fmt_pmol(v: f64) -> String {
    let d = if v.abs() < 1.0 { 4 } else { 2 };
    let s = format!("{:.prec$}", v, prec = d);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

/// One line of a reaction recipe.
#[derive(Clone, Debug, PartialEq)]
pub struct Component {
    /// English display name (also the translation key).
    pub name: &'static str,
    /// Volume per reaction, µL.
    pub per_rxn: f64,
    /// Volume for the whole mix (or for all tubes), µL.
    pub total: f64,
    /// True for the template DNA, which goes into each tube by itself instead of the mix.
    pub separate: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcrMix {
    pub volume_ul: f64,
    pub reactions: usize,
    pub overage_pct: f64,
    /// Reactions the master mix is prepared for: `reactions × (1 + overage / 100)`.
    pub mix_reactions: f64,
    /// In pipetting order: buffer, dNTPs, forward primer, reverse primer, polymerase, water,
    /// then the template DNA (marked `separate`).
    pub components: Vec<Component>,
    /// Master mix per reaction (everything except the template), µL, and its total.
    pub mix_per_rxn: f64,
    pub mix_total: f64,
    /// Template DNA for all tubes: `reactions × 1 µL`.
    pub template_total: f64,
    /// Master-mix components pipetted below 1 µL per reaction: name and volume.
    pub small: Vec<(&'static str, f64)>,
}

/// PCR master mix for `reactions` reactions of `volume_ul` µL with `overage_pct` percent extra
/// to cover pipetting loss.
pub fn pcr_master_mix(volume_ul: f64, reactions: usize, overage_pct: f64) -> Result<PcrMix, &'static str> {
    if !(volume_ul >= 10.0) {
        return Err("The reaction volume must be at least 10 µL.");
    }
    if reactions == 0 {
        return Err("At least one reaction is needed.");
    }
    let overage = if overage_pct.is_finite() { overage_pct.clamp(0.0, 100.0) } else { 0.0 };
    let mix_reactions = reactions as f64 * (1.0 + overage / 100.0);
    let buffer = round_to(volume_ul * 0.10, 3);
    let dntp = round_to(volume_ul * 0.02, 3);
    let fwd = round_to(volume_ul * 0.04, 3);
    let rev = round_to(volume_ul * 0.04, 3);
    let pol = round_to(volume_ul * 0.01, 3);
    let water = round_to(volume_ul - TEMPLATE_UL - buffer - dntp - fwd - rev - pol, 3);
    let mut components: Vec<Component> = Vec::new();
    let mut small: Vec<(&'static str, f64)> = Vec::new();
    let mut add = |name: &'static str, per_rxn: f64| {
        if per_rxn < 1.0 - 1e-9 {
            small.push((name, per_rxn));
        }
        // a single reaction is not rounded: its total is exactly the per-reaction volume
        let total = if (mix_reactions - 1.0).abs() < 1e-9 { per_rxn } else { round_up_tenth(per_rxn * mix_reactions) };
        components.push(Component { name, per_rxn, total, separate: false });
    };
    add("10× PCR buffer", buffer);
    add("dNTP mix (10 mM each)", dntp);
    add("Forward primer (10 µM)", fwd);
    add("Reverse primer (10 µM)", rev);
    add("Polymerase (5 U/µL)", pol);
    add("Nuclease-free water", water);
    components.push(Component {
        name: "Template DNA",
        per_rxn: TEMPLATE_UL,
        total: reactions as f64 * TEMPLATE_UL,
        separate: true,
    });
    let mix_per_rxn = round_to(volume_ul - TEMPLATE_UL, 3);
    let mix_total = round_to(components.iter().filter(|c| !c.separate).map(|c| c.total).sum::<f64>(), 3);
    Ok(PcrMix {
        volume_ul,
        reactions,
        overage_pct: overage,
        mix_reactions,
        components,
        mix_per_rxn,
        mix_total,
        template_total: reactions as f64 * TEMPLATE_UL,
        small,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct LigationInput {
    /// Vector length, bp.
    pub vector_bp: usize,
    /// Insert length, bp.
    pub insert_bp: usize,
    /// Vector DNA in the reaction, ng.
    pub vector_ng: f64,
    /// Insert : vector molar ratio (3.0 for a three-fold molar excess of insert).
    pub ratio: f64,
    /// Vector stock concentration, ng/µL.
    pub vector_stock: f64,
    /// Insert stock concentration, ng/µL.
    pub insert_stock: f64,
    /// Reaction volume, µL.
    pub reaction_ul: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LigationRecipe {
    /// Vector DNA in the reaction, ng (as entered).
    pub vector_ng: f64,
    pub vector_pmol: f64,
    pub insert_pmol: f64,
    /// Insert DNA needed for the chosen molar ratio, ng.
    pub insert_ng: f64,
    pub vector_ul: f64,
    pub insert_ul: f64,
    /// 10× T4 DNA ligase buffer, µL.
    pub buffer_ul: f64,
    /// T4 DNA ligase (400 U/µL), µL.
    pub ligase_ul: f64,
    /// Nuclease-free water to volume, µL (0 when the DNA overfills the reaction).
    pub water_ul: f64,
    pub reaction_ul: f64,
    /// µL by which the DNA, buffer and ligase exceed the reaction volume (0 when they fit).
    pub overfill_ul: f64,
    /// Suggested stock concentration (ng/µL) that puts the vector in a pipettable 1 µL, when the
    /// current stock needs less than 1 µL. Same for the insert.
    pub vector_dilute_to: Option<f64>,
    pub insert_dilute_to: Option<f64>,
}

/// Ligation recipe for a vector and an insert at the chosen insert : vector molar ratio.
pub fn ligation_setup(input: &LigationInput) -> Result<LigationRecipe, &'static str> {
    if input.vector_bp == 0 {
        return Err("Enter the vector length in bp.");
    }
    if input.insert_bp == 0 {
        return Err("Enter the insert length in bp.");
    }
    if !(input.vector_ng > 0.0) {
        return Err("Enter the amount of vector DNA in ng.");
    }
    if !(input.ratio > 0.0) {
        return Err("Enter a molar ratio above zero.");
    }
    if !(input.vector_stock > 0.0) {
        return Err("Enter the concentration of the vector stock.");
    }
    if !(input.insert_stock > 0.0) {
        return Err("Enter the concentration of the insert stock.");
    }
    if !(input.reaction_ul >= 10.0) {
        return Err("The reaction volume must be at least 10 µL.");
    }
    let vector_pmol = pmol_of(input.vector_ng, input.vector_bp);
    let insert_ng = input.vector_ng * input.ratio * input.insert_bp as f64 / input.vector_bp as f64;
    let insert_pmol = pmol_of(insert_ng, input.insert_bp);
    let vector_ul = input.vector_ng / input.vector_stock;
    let insert_ul = insert_ng / input.insert_stock;
    let buffer_ul = round_to(input.reaction_ul * 0.10, 2);
    let ligase_ul = LIGASE_UL;
    let used = vector_ul + insert_ul + buffer_ul + ligase_ul;
    let water_raw = input.reaction_ul - used;
    let (water_ul, overfill_ul) = if water_raw < 0.0 { (0.0, -water_raw) } else { (water_raw, 0.0) };
    // A volume under 1 µL cannot be pipetted reliably: suggest a dilution that puts the DNA in 1 µL.
    let dilute = |needed_ng: f64, ul: f64| if ul > 0.0 && ul < 1.0 - 1e-9 { Some(round_to(needed_ng, 1)) } else { None };
    Ok(LigationRecipe {
        vector_ng: input.vector_ng,
        vector_pmol,
        insert_pmol,
        insert_ng,
        vector_ul,
        insert_ul,
        buffer_ul,
        ligase_ul,
        water_ul,
        reaction_ul: input.reaction_ul,
        overfill_ul,
        vector_dilute_to: dilute(input.vector_ng, vector_ul),
        insert_dilute_to: dilute(insert_ng, insert_ul),
    })
}

/// Range of separation of linear DNA molecules in gels of standard low-EEO agarose
/// (Sambrook & Russell, Molecular Cloning, 3rd ed., Table 5-5):
/// agarose % (w/v), smallest and largest fragment, bp.
pub const AGAROSE_TABLE: [(f64, u32, u32); 7] = [
    (0.3, 5_000, 60_000),
    (0.6, 1_000, 20_000),
    (0.7, 800, 10_000),
    (0.9, 500, 7_000),
    (1.2, 400, 6_000),
    (1.5, 200, 3_000),
    (2.0, 100, 2_000),
];

/// Ethidium bromide stock concentration, mg/mL, and the working concentration in the gel, µg/mL.
pub const ETBR_STOCK_MG_ML: f64 = 10.0;
pub const ETBR_WORKING_UG_ML: f64 = 0.5;
/// 6× gel-loading buffer added per sample, as a fraction of the sample volume.
pub const LOADING_BUFFER_VOLUMES: f64 = 0.20;

/// Electrophoresis buffers for native double-stranded DNA (Sambrook & Russell, Table 5-3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GelBuffer {
    Tae,
    Tbe,
    Tpe,
}

impl GelBuffer {
    pub const ALL: [GelBuffer; 3] = [GelBuffer::Tae, GelBuffer::Tbe, GelBuffer::Tpe];

    /// Name with the working concentration, e.g. `TAE (1×)`.
    pub fn name(self) -> &'static str {
        match self {
            GelBuffer::Tae => "TAE (1×)",
            GelBuffer::Tbe => "TBE (0.5×)",
            GelBuffer::Tpe => "TPE (1×)",
        }
    }

    /// The stock solution the working buffer is diluted from, e.g. `50× TAE stock`.
    pub fn stock_name(self) -> &'static str {
        match self {
            GelBuffer::Tae => "50× TAE stock",
            GelBuffer::Tbe => "5× TBE stock",
            GelBuffer::Tpe => "10× TPE stock",
        }
    }

    /// Stock : working dilution factor (50× TAE is diluted 50-fold to 1×; 5× TBE 10-fold to 0.5×).
    pub fn dilution(self) -> f64 {
        match self {
            GelBuffer::Tae => 50.0,
            GelBuffer::Tbe => 10.0,
            GelBuffer::Tpe => 10.0,
        }
    }

    /// One litre of the stock solution (Sambrook & Russell, Table 5-3).
    pub fn stock_recipe(self) -> &'static str {
        match self {
            GelBuffer::Tae => "50× TAE (1 L): 242 g Tris base, 57.1 mL glacial acetic acid, 100 mL 0.5 M EDTA (pH 8.0)",
            GelBuffer::Tbe => "5× TBE (1 L): 54 g Tris base, 27.5 g boric acid, 20 mL 0.5 M EDTA (pH 8.0)",
            GelBuffer::Tpe => "10× TPE (1 L): 108 g Tris base, 15.5 mL 85% phosphoric acid, 40 mL 0.5 M EDTA (pH 8.0)",
        }
    }
}

/// Points raised by [`agarose_gel`] about the chosen gel (English keys, translated by the UI).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GelWarning {
    /// No agarose percentage in the table resolves both fragment sizes.
    NotCovered,
    /// The largest fragment is longer than about 60 kb.
    AboveRange,
    /// The smallest fragment is shorter than about 100 bp.
    BelowRange,
    /// Below 0.5 % agarose, which is fragile.
    Fragile,
    /// TBE: borate inhibits ligation and glass-bead purification.
    Borate,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgaroseGelInput {
    /// Smallest fragment to resolve, bp.
    pub min_bp: u32,
    /// Largest fragment to resolve, bp.
    pub max_bp: u32,
    /// Gel volume, mL.
    pub gel_ml: f64,
    pub buffer: GelBuffer,
    /// Distance between the electrodes, cm.
    pub electrode_cm: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgaroseGelRecipe {
    /// Recommended agarose concentration, % (w/v).
    pub percent: f64,
    /// Range of separation of that concentration (Table 5-5), bp: smallest and largest fragment.
    pub range_bp: (u32, u32),
    /// True when both fragment sizes fall inside [`Self::range_bp`].
    pub covered: bool,
    /// Agarose to weigh, g.
    pub agarose_g: f64,
    pub gel_ml: f64,
    pub buffer: GelBuffer,
    /// Buffer stock to measure, mL.
    pub stock_ml: f64,
    /// Water to make the gel volume, mL.
    pub water_ml: f64,
    /// Ethidium bromide (10 mg/mL stock) for 0.5 µg/mL, µL.
    pub etbr_ul: f64,
    pub electrode_cm: f64,
    /// Voltage at 1 V/cm and at 5 V/cm, the recommended 1–5 V/cm range, V.
    pub volts_low: f64,
    pub volts_high: f64,
    pub warnings: Vec<GelWarning>,
}

/// The agarose concentration (index into [`AGAROSE_TABLE`]) that best resolves `min_bp..=max_bp`:
/// the lowest percentage whose range covers both sizes or, when none does, the one whose range
/// misses them by the smallest factor.
pub fn pick_agarose(min_bp: u32, max_bp: u32) -> usize {
    let mut best = (f64::INFINITY, 0usize);
    for (i, &(_, lo, hi)) in AGAROSE_TABLE.iter().enumerate() {
        let mut miss = 0.0f64;
        if lo > min_bp {
            miss += (lo as f64 / min_bp as f64).ln();
        }
        if hi < max_bp {
            miss += (max_bp as f64 / hi as f64).ln();
        }
        // a strict improvement only, so equal misses keep the lowest concentration
        if miss < best.0 - 1e-12 {
            best = (miss, i);
        }
    }
    best.1
}

/// Casting and running recipe for a horizontal agarose gel.
pub fn agarose_gel(input: &AgaroseGelInput) -> Result<AgaroseGelRecipe, &'static str> {
    if input.min_bp == 0 || input.max_bp == 0 {
        return Err("Enter the fragment sizes in bp.");
    }
    if input.min_bp > input.max_bp {
        return Err("The largest fragment must be at least as long as the smallest.");
    }
    if !(input.gel_ml >= 5.0 && input.gel_ml <= 5000.0) {
        return Err("Enter a gel volume between 5 and 5000 mL.");
    }
    if !(input.electrode_cm >= 1.0 && input.electrode_cm <= 200.0) {
        return Err("Enter an electrode spacing between 1 and 200 cm.");
    }
    let (percent, lo, hi) = AGAROSE_TABLE[pick_agarose(input.min_bp, input.max_bp)];
    let covered = input.min_bp >= lo && input.max_bp <= hi;
    let mut warnings = Vec::new();
    if input.max_bp > 60_000 {
        warnings.push(GelWarning::AboveRange);
    }
    if input.min_bp < 100 {
        warnings.push(GelWarning::BelowRange);
    }
    if !covered && warnings.is_empty() {
        warnings.push(GelWarning::NotCovered);
    }
    if percent < 0.5 {
        warnings.push(GelWarning::Fragile);
    }
    if input.buffer == GelBuffer::Tbe {
        warnings.push(GelWarning::Borate);
    }
    let stock_ml = round_to(input.gel_ml / input.buffer.dilution(), 3);
    Ok(AgaroseGelRecipe {
        percent,
        range_bp: (lo, hi),
        covered,
        agarose_g: round_to(percent * input.gel_ml / 100.0, 3),
        gel_ml: input.gel_ml,
        buffer: input.buffer,
        stock_ml,
        water_ml: round_to(input.gel_ml - stock_ml, 3),
        // C1V1 = C2V2: 0.5 µg/mL from 10 mg/mL is 0.05 µL of stock per mL of gel
        etbr_ul: round_to(input.gel_ml * ETBR_WORKING_UG_ML / (ETBR_STOCK_MG_ML * 1000.0) * 1000.0, 2),
        electrode_cm: input.electrode_cm,
        volts_low: round_to(input.electrode_cm * 1.0, 2),
        volts_high: round_to(input.electrode_cm * 5.0, 2),
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comp<'a>(m: &'a PcrMix, name: &str) -> &'a Component {
        m.components.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no component {}", name))
    }

    #[test]
    fn pcr_mix_for_a_standard_25_ul_reaction() {
        let m = pcr_master_mix(25.0, 1, 0.0).unwrap();
        assert_eq!(m.components.len(), 7);
        assert_eq!(comp(&m, "10× PCR buffer").per_rxn, 2.5);
        assert_eq!(comp(&m, "dNTP mix (10 mM each)").per_rxn, 0.5);
        assert_eq!(comp(&m, "Forward primer (10 µM)").per_rxn, 1.0);
        assert_eq!(comp(&m, "Reverse primer (10 µM)").per_rxn, 1.0);
        assert_eq!(comp(&m, "Polymerase (5 U/µL)").per_rxn, 0.25);
        assert_eq!(comp(&m, "Nuclease-free water").per_rxn, 18.75);
        let template = comp(&m, "Template DNA");
        assert!(template.separate);
        assert_eq!((template.per_rxn, template.total), (1.0, 1.0));
        // the recipe adds up to the reaction volume
        let sum: f64 = m.components.iter().map(|c| c.per_rxn).sum();
        assert!((sum - 25.0).abs() < 1e-9, "sum {}", sum);
        assert_eq!(m.mix_per_rxn, 24.0);
        assert_eq!(m.mix_total, 24.0);
        assert_eq!(m.template_total, 1.0);
        // the volumes below 1 µL are flagged
        assert_eq!(m.small, vec![("dNTP mix (10 mM each)", 0.5), ("Polymerase (5 U/µL)", 0.25)]);
        // the buffer and dNTPs are standard final concentrations: 1× and 0.2 mM each
        assert!((2.5_f64 / 25.0 - 0.1).abs() < 1e-9);
        assert!((0.5_f64 / 25.0 * 10.0 - 0.2).abs() < 1e-9);
        // primers at 0.4 µM, polymerase at 1.25 U per 25 µL
        assert!((1.0_f64 / 25.0 * 10.0 - 0.4).abs() < 1e-9);
        assert!((0.25_f64 * 5.0 - 1.25).abs() < 1e-9);
    }

    #[test]
    fn pcr_master_mix_scales_with_reactions_and_overage() {
        let m = pcr_master_mix(25.0, 4, 10.0).unwrap();
        assert!((m.mix_reactions - 4.4).abs() < 1e-9);
        // 2.5 µL × 4.4 = 11.0; 0.25 µL × 4.4 = 1.1; 18.75 × 4.4 = 82.5
        assert_eq!(comp(&m, "10× PCR buffer").total, 11.0);
        assert_eq!(comp(&m, "Polymerase (5 U/µL)").total, 1.1);
        assert_eq!(comp(&m, "Nuclease-free water").total, 82.5);
        // the template is not scaled: one µL per tube
        assert_eq!(comp(&m, "Template DNA").total, 4.0);
        assert_eq!(m.template_total, 4.0);
        // totals add up to the mix total
        let sum: f64 = m.components.iter().filter(|c| !c.separate).map(|c| c.total).sum();
        assert!((sum - m.mix_total).abs() < 1e-9, "{} vs {}", sum, m.mix_total);
        assert!((m.mix_total - 24.0 * 4.4).abs() < 1e-9, "{}", m.mix_total);
        // totals are rounded up to 0.1 µL, never below the calculated volume:
        // 3 reactions + 10 % = 3.3 → buffer 8.25 → 8.3, polymerase 0.825 → 0.9, water 61.875 → 61.9
        let m3 = pcr_master_mix(25.0, 3, 10.0).unwrap();
        assert!((m3.mix_reactions - 3.3).abs() < 1e-9);
        assert_eq!(comp(&m3, "10× PCR buffer").total, 8.3);
        assert_eq!(comp(&m3, "Polymerase (5 U/µL)").total, 0.9);
        assert_eq!(comp(&m3, "Nuclease-free water").total, 61.9);
        assert_eq!(comp(&m3, "Forward primer (10 µM)").total, 3.3);
        assert_eq!(m3.template_total, 3.0);
        // no overage: 4 reactions give exactly four times the per-reaction volume
        let plain = pcr_master_mix(25.0, 4, 0.0).unwrap();
        assert_eq!(comp(&plain, "10× PCR buffer").total, 10.0);
        assert_eq!(plain.mix_total, 96.0);
        assert_eq!(plain.template_total, 4.0);
    }

    #[test]
    fn pcr_mix_volumes_add_up_and_bad_input_is_rejected() {
        for v in [10.0, 20.0, 25.0, 50.0] {
            let m = pcr_master_mix(v, 1, 0.0).unwrap();
            let sum: f64 = m.components.iter().map(|c| c.per_rxn).sum();
            assert!((sum - v).abs() < 1e-9, "{} µL recipe sums to {}", v, sum);
            assert!(comp(&m, "Nuclease-free water").per_rxn > 0.0);
            assert_eq!(m.mix_per_rxn + comp(&m, "Template DNA").per_rxn, v);
        }
        assert!(pcr_master_mix(5.0, 1, 0.0).is_err());
        assert!(pcr_master_mix(f64::NAN, 1, 0.0).is_err());
        assert!(pcr_master_mix(25.0, 0, 0.0).is_err());
        // a negative overage counts as none; a huge one is capped at 100 %
        assert_eq!(pcr_master_mix(25.0, 2, -10.0).unwrap().mix_reactions, 2.0);
        assert_eq!(pcr_master_mix(25.0, 2, 500.0).unwrap().mix_reactions, 4.0);
        assert!(pcr_master_mix(25.0, 1, f64::NAN).unwrap().mix_reactions == 1.0);
    }

    #[test]
    fn pmol_conversion_matches_the_bench_rule() {
        // 660 ng of a 1 kb fragment is 1 pmol; 50 ng of a 4923 bp plasmid is 0.0154 pmol
        assert!((pmol_of(660.0, 1000) - 1.0).abs() < 1e-9);
        assert!((pmol_of(50.0, 4923) - 0.015387).abs() < 1e-5);
        assert_eq!(pmol_of(50.0, 0), 0.0);
        assert_eq!(fmt_ul(2.5), "2.5");
        assert_eq!(fmt_ul(0.25), "0.25");
        assert_eq!(fmt_ul(18.75), "18.75");
        assert_eq!(fmt_ul(2.0), "2");
        assert_eq!(fmt_ul(0.0853), "0.085");
        assert_eq!(fmt_ul(0.0), "0");
        assert_eq!(fmt_pmol(0.01539), "0.0154");
        assert_eq!(fmt_pmol(12.5), "12.5");
    }

    fn input() -> LigationInput {
        LigationInput { vector_bp: 4923, insert_bp: 140, vector_ng: 50.0, ratio: 3.0, vector_stock: 50.0, insert_stock: 50.0, reaction_ul: 20.0 }
    }

    #[test]
    fn ligation_setup_for_a_typical_cloning() {
        let r = ligation_setup(&input()).unwrap();
        assert!((r.vector_pmol - 0.015387).abs() < 1e-5, "{}", r.vector_pmol);
        // insert ng = 50 × 3 × 140 / 4923 = 4.266 ng, i.e. three times the vector's pmol
        assert!((r.insert_ng - 4.2657).abs() < 1e-3, "{}", r.insert_ng);
        assert!((r.insert_pmol - 3.0 * r.vector_pmol).abs() < 1e-6);
        assert!((r.vector_ul - 1.0).abs() < 1e-9);
        assert!((r.insert_ul - 0.0853).abs() < 1e-4);
        assert_eq!(r.buffer_ul, 2.0);
        assert_eq!(r.ligase_ul, 1.0);
        assert!((r.water_ul - (20.0 - 1.0 - r.insert_ul - 2.0 - 1.0)).abs() < 1e-3);
        assert_eq!(r.overfill_ul, 0.0);
        // the volumes add up to the reaction volume
        let sum = r.vector_ul + r.insert_ul + r.buffer_ul + r.ligase_ul + r.water_ul;
        assert!((sum - 20.0).abs() < 1e-6, "sum {}", sum);
        // the vector is pipettable as it is; the insert volume is under 1 µL, so a dilution is suggested
        assert_eq!(r.vector_dilute_to, None);
        assert_eq!(r.insert_dilute_to, Some(4.3));
        // a 1:1 ratio asks for a third of the insert
        let mut i1 = input();
        i1.ratio = 1.0;
        assert!((ligation_setup(&i1).unwrap().insert_ng - 4.2657 / 3.0).abs() < 1e-3);
    }

    #[test]
    fn ligation_reports_an_overfilled_reaction_and_bad_input() {
        let mut over = input();
        over.vector_ng = 1000.0;
        over.vector_stock = 100.0;
        over.vector_bp = 5000;
        over.insert_bp = 5000;
        over.ratio = 3.0;
        over.insert_stock = 300.0;
        // 10 µL vector + 10 µL insert + 2 µL buffer + 1 µL ligase = 23 µL in a 20 µL reaction
        let r = ligation_setup(&over).unwrap();
        assert_eq!(r.vector_ul, 10.0);
        assert!((r.insert_ul - 10.0).abs() < 1e-9);
        assert_eq!(r.water_ul, 0.0);
        assert!((r.overfill_ul - 3.0).abs() < 1e-6, "{}", r.overfill_ul);
        assert_eq!((r.vector_dilute_to, r.insert_dilute_to), (None, None));
        // a weak vector stock takes a larger share of the reaction
        let mut weak = input();
        weak.vector_stock = 10.0;
        let w = ligation_setup(&weak).unwrap();
        assert_eq!(w.vector_ul, 5.0);
        assert!(w.water_ul > 0.0);
        // bad input
        let bad = |f: &dyn Fn(&mut LigationInput)| { let mut i = input(); f(&mut i); ligation_setup(&i).unwrap_err() };
        assert!(bad(&|i| i.vector_bp = 0).contains("vector length"));
        assert!(bad(&|i| i.insert_bp = 0).contains("insert length"));
        assert!(bad(&|i| i.vector_ng = 0.0).contains("vector DNA"));
        assert!(bad(&|i| i.ratio = 0.0).contains("molar ratio"));
        assert!(bad(&|i| i.vector_stock = 0.0).contains("vector stock"));
        assert!(bad(&|i| i.insert_stock = -1.0).contains("insert stock"));
        assert!(bad(&|i| i.reaction_ul = 5.0).contains("reaction volume"));
        assert_eq!(bad(&|i| i.vector_bp = 0), "Enter the vector length in bp.");
    }

    #[test]
    fn longer_inserts_need_more_dna_and_larger_ratios_scale_linearly() {
        // a 3 kb insert at 1:3 into 50 ng of a 5 kb vector: 50 × 3 × 3000 / 5000 = 90 ng
        let base = LigationInput { vector_bp: 5000, insert_bp: 3000, vector_ng: 50.0, ratio: 3.0, vector_stock: 100.0, insert_stock: 100.0, reaction_ul: 20.0 };
        let r = ligation_setup(&base).unwrap();
        assert!((r.insert_ng - 90.0).abs() < 1e-9);
        assert!((r.vector_ul - 0.5).abs() < 1e-9 && (r.insert_ul - 0.9).abs() < 1e-9);
        assert_eq!(r.vector_dilute_to, Some(50.0));
        assert_eq!(r.insert_dilute_to, Some(90.0));
        let mut r5 = base.clone();
        r5.ratio = 5.0;
        assert!((ligation_setup(&r5).unwrap().insert_ng - 150.0).abs() < 1e-9);
    }

    fn gel(min_bp: u32, max_bp: u32, gel_ml: f64, buffer: GelBuffer) -> AgaroseGelInput {
        AgaroseGelInput { min_bp, max_bp, gel_ml, buffer, electrode_cm: 20.0 }
    }

    #[test]
    fn agarose_gel_for_a_typical_mini_gel() {
        // 500 bp to 3 kb: 0.9 % agarose resolves 0.5–7 kb; a 50 mL gel of 1× TAE
        let r = agarose_gel(&gel(500, 3000, 50.0, GelBuffer::Tae)).unwrap();
        assert_eq!(r.percent, 0.9);
        assert_eq!(r.range_bp, (500, 7000));
        assert!(r.covered);
        assert_eq!(r.agarose_g, 0.45);
        assert_eq!(r.stock_ml, 1.0);
        assert_eq!(r.water_ml, 49.0);
        assert_eq!(r.etbr_ul, 2.5);
        assert_eq!((r.volts_low, r.volts_high), (20.0, 100.0));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        // the gel volume is the buffer volume: stock + water
        let r = agarose_gel(&gel(500, 3000, 30.0, GelBuffer::Tae)).unwrap();
        assert_eq!(r.agarose_g, 0.27);
        assert!((r.stock_ml + r.water_ml - 30.0).abs() < 1e-9);
        assert_eq!(r.stock_ml, 0.6);
        assert_eq!(r.water_ml, 29.4);
        assert_eq!(r.etbr_ul, 1.5);
        // a longer electrode spacing needs more volts for the same V/cm
        let mut wide = gel(500, 3000, 50.0, GelBuffer::Tae);
        wide.electrode_cm = 30.0;
        let r = agarose_gel(&wide).unwrap();
        assert_eq!((r.volts_low, r.volts_high), (30.0, 150.0));
    }

    #[test]
    fn agarose_percentage_follows_the_resolution_table() {
        // the lowest percentage that covers both sizes wins: 1–5 kb is inside 0.6 % (1–20 kb)
        assert_eq!(AGAROSE_TABLE[pick_agarose(500, 3000)].0, 0.9);
        assert_eq!(AGAROSE_TABLE[pick_agarose(1000, 5000)].0, 0.6);
        assert_eq!(AGAROSE_TABLE[pick_agarose(1000, 15000)].0, 0.6);
        assert_eq!(AGAROSE_TABLE[pick_agarose(1000, 20000)].0, 0.6);
        assert_eq!(AGAROSE_TABLE[pick_agarose(4000, 8000)].0, 0.6);
        assert_eq!(AGAROSE_TABLE[pick_agarose(400, 6000)].0, 1.2);
        assert_eq!(AGAROSE_TABLE[pick_agarose(200, 800)].0, 1.5);
        assert_eq!(AGAROSE_TABLE[pick_agarose(100, 500)].0, 2.0);
        assert_eq!(AGAROSE_TABLE[pick_agarose(100, 2000)].0, 2.0);
        assert_eq!(AGAROSE_TABLE[pick_agarose(8000, 40000)].0, 0.3);
        // exact table boundaries are covered
        let r = agarose_gel(&gel(100, 2000, 50.0, GelBuffer::Tae)).unwrap();
        assert!(r.covered && r.warnings.is_empty(), "{:?}", r.warnings);
        let r = agarose_gel(&gel(5000, 60_000, 50.0, GelBuffer::Tae)).unwrap();
        assert_eq!(r.percent, 0.3);
        assert!(r.covered);
        assert_eq!(r.warnings, vec![GelWarning::Fragile], "0.3 % is fragile, but 60 kb is still in range");
        // no single percentage covers 150 bp to 2.5 kb: 2.0 % (0.1–2 kb) misses by the least
        let r = agarose_gel(&gel(150, 2500, 50.0, GelBuffer::Tae)).unwrap();
        assert_eq!(r.percent, 2.0);
        assert_eq!(r.range_bp, (100, 2000));
        assert!(!r.covered);
        assert_eq!(r.warnings, vec![GelWarning::NotCovered]);
        // beyond the table: over 60 kb needs PFGE, under 100 bp a polyacrylamide gel
        let r = agarose_gel(&gel(5000, 100_000, 50.0, GelBuffer::Tae)).unwrap();
        assert_eq!(r.percent, 0.3);
        assert!(r.warnings.contains(&GelWarning::AboveRange));
        assert!(!r.warnings.contains(&GelWarning::NotCovered));
        let r = agarose_gel(&gel(50, 300, 50.0, GelBuffer::Tae)).unwrap();
        assert_eq!(r.percent, 2.0);
        assert!(r.warnings.contains(&GelWarning::BelowRange));
        assert!(!r.warnings.contains(&GelWarning::NotCovered));
    }

    #[test]
    fn gel_buffers_dilute_from_their_stocks_and_tbe_warns_about_ligation() {
        assert_eq!(GelBuffer::ALL.map(|b| b.dilution()), [50.0, 10.0, 10.0]);
        assert!(GelBuffer::Tae.stock_recipe().contains("242 g Tris"));
        assert!(GelBuffer::Tbe.stock_recipe().contains("27.5 g boric acid"));
        assert!(GelBuffer::Tpe.stock_recipe().contains("15.5 mL 85% phosphoric acid"));
        // 5× TBE is diluted 10-fold to the 0.5× working solution: 50 mL of gel take 5 mL of stock
        let r = agarose_gel(&gel(500, 3000, 50.0, GelBuffer::Tbe)).unwrap();
        assert_eq!(r.buffer, GelBuffer::Tbe);
        assert_eq!(r.stock_ml, 5.0);
        assert_eq!(r.water_ml, 45.0);
        assert_eq!(r.etbr_ul, 2.5);
        assert_eq!(r.warnings, vec![GelWarning::Borate]);
        // 10× TPE is diluted 10-fold to 1× as well
        let r = agarose_gel(&gel(500, 3000, 50.0, GelBuffer::Tpe)).unwrap();
        assert_eq!((r.stock_ml, r.water_ml), (5.0, 45.0));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        // a 0.6 % TBE gel for 1.5–15 kb fragments carries only the borate warning
        let r = agarose_gel(&gel(1500, 15000, 100.0, GelBuffer::Tbe)).unwrap();
        assert_eq!(r.percent, 0.6);
        assert!(r.covered);
        assert_eq!((r.agarose_g, r.stock_ml, r.water_ml, r.etbr_ul), (0.6, 10.0, 90.0, 5.0));
        assert_eq!(r.warnings, vec![GelWarning::Borate]);
        // a 0.3 % TBE gel is fragile as well as borate-buffered
        let r = agarose_gel(&gel(20_000, 40_000, 100.0, GelBuffer::Tbe)).unwrap();
        assert_eq!(r.percent, 0.3);
        assert_eq!(r.warnings, vec![GelWarning::Fragile, GelWarning::Borate]);
    }

    #[test]
    fn agarose_gel_rejects_bad_input() {
        let bad = |f: &dyn Fn(&mut AgaroseGelInput)| { let mut i = gel(500, 3000, 50.0, GelBuffer::Tae); f(&mut i); agarose_gel(&i).unwrap_err() };
        assert_eq!(bad(&|i| i.min_bp = 0), "Enter the fragment sizes in bp.");
        assert_eq!(bad(&|i| i.max_bp = 0), "Enter the fragment sizes in bp.");
        assert_eq!(bad(&|i| i.min_bp = 4000), "The largest fragment must be at least as long as the smallest.");
        assert_eq!(bad(&|i| i.gel_ml = 2.0), "Enter a gel volume between 5 and 5000 mL.");
        assert_eq!(bad(&|i| i.gel_ml = f64::NAN), "Enter a gel volume between 5 and 5000 mL.");
        assert_eq!(bad(&|i| i.gel_ml = 9000.0), "Enter a gel volume between 5 and 5000 mL.");
        assert_eq!(bad(&|i| i.electrode_cm = 0.0), "Enter an electrode spacing between 1 and 200 cm.");
        assert_eq!(bad(&|i| i.electrode_cm = f64::INFINITY), "Enter an electrode spacing between 1 and 200 cm.");
    }
}
