//! Bench media and antibiotic recipes.
//!
//! Sambrook & Russell, *Molecular Cloning*, 3rd ed., Appendix 2: liquid media for
//! *E. coli* (pp. A2.2–A2.4), agar for plates and top agar (p. A2.5) and Table A2-1 (antibiotic
//! stock solutions and working concentrations, p. A2.6).

/// One ingredient of a medium, per litre.
pub struct MediaComponent {
    /// Display name (also the translation key).
    pub name: &'static str,
    /// Amount per litre of medium.
    pub per_liter: f64,
    /// `g` or `mL`.
    pub unit: &'static str,
}

pub struct Medium {
    /// Display name (also the translation key).
    pub name: &'static str,
    pub components: &'static [MediaComponent],
}

const fn c(name: &'static str, per_liter: f64, unit: &'static str) -> MediaComponent {
    MediaComponent { name, per_liter, unit }
}

/// Liquid media for *E. coli* (Appendix 2, pp. A2.2–A2.4).
pub const MEDIA: &[Medium] = &[
    Medium { name: "LB medium", components: &[c("Tryptone", 10.0, "g"), c("Yeast extract", 5.0, "g"), c("NaCl", 10.0, "g")] },
    Medium { name: "2× YT medium", components: &[c("Tryptone", 16.0, "g"), c("Yeast extract", 10.0, "g"), c("NaCl", 5.0, "g")] },
    Medium {
        name: "SOB medium",
        components: &[c("Tryptone", 20.0, "g"), c("Yeast extract", 5.0, "g"), c("NaCl", 0.5, "g"), c("KCl (250 mM)", 10.0, "mL"), c("MgCl₂ (2 M, add before use)", 5.0, "mL")],
    },
    Medium {
        name: "SOC medium",
        components: &[
            c("Tryptone", 20.0, "g"),
            c("Yeast extract", 5.0, "g"),
            c("NaCl", 0.5, "g"),
            c("KCl (250 mM)", 10.0, "mL"),
            c("MgCl₂ (2 M, add before use)", 5.0, "mL"),
            c("Glucose (1 M)", 20.0, "mL"),
        ],
    },
    Medium {
        name: "Terrific Broth (TB)",
        components: &[c("Tryptone", 12.0, "g"), c("Yeast extract", 24.0, "g"), c("Glycerol", 4.0, "mL"), c("Phosphate buffer (0.17 M KH₂PO₄, 0.72 M K₂HPO₄)", 100.0, "mL")],
    },
    Medium {
        name: "NZCYM medium",
        components: &[c("NZ-amine", 10.0, "g"), c("NaCl", 5.0, "g"), c("Yeast extract", 5.0, "g"), c("Casamino acids", 1.0, "g"), c("MgSO₄·7H₂O", 2.0, "g")],
    },
    Medium { name: "NZYM medium", components: &[c("NZ-amine", 10.0, "g"), c("NaCl", 5.0, "g"), c("Yeast extract", 5.0, "g"), c("MgSO₄·7H₂O", 2.0, "g")] },
    Medium { name: "NZM medium", components: &[c("NZ-amine", 10.0, "g"), c("NaCl", 5.0, "g"), c("MgSO₄·7H₂O", 2.0, "g")] },
    Medium {
        name: "M9 minimal medium",
        components: &[c("5× M9 salts", 200.0, "mL"), c("MgSO₄ (1 M)", 2.0, "mL"), c("Glucose (20 %)", 20.0, "mL"), c("CaCl₂ (1 M)", 0.1, "mL")],
    },
    Medium { name: "GYT medium", components: &[c("Glycerol", 100.0, "mL"), c("Yeast extract", 1.25, "g"), c("Tryptone", 2.5, "g")] },
];

/// Agar added to a liquid medium before autoclaving (Appendix 2, p. A2.5).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Agar {
    None,
    /// Bacto agar for plates: 15 g per litre.
    Plates,
    /// Bacto agar for top agar: 7 g per litre.
    Top,
}

impl Agar {
    pub const ALL: [Agar; 3] = [Agar::None, Agar::Plates, Agar::Top];

    /// Display name (also the translation key).
    pub fn label(self) -> &'static str {
        match self {
            Agar::None => "None",
            Agar::Plates => "Agar for plates (15 g/L)",
            Agar::Top => "Agar for top agar (7 g/L)",
        }
    }

    /// Grams of agar per litre of medium.
    pub fn grams_per_liter(self) -> f64 {
        match self {
            Agar::None => 0.0,
            Agar::Plates => 15.0,
            Agar::Top => 7.0,
        }
    }

    /// Row name in the ingredient table (the translation key).
    pub fn component_name(self) -> &'static str {
        match self {
            Agar::None => "",
            Agar::Plates => "Agar (plates)",
            Agar::Top => "Agar (top agar)",
        }
    }
}

/// One scaled line of a medium recipe.
#[derive(Clone, Debug, PartialEq)]
pub struct Ingredient {
    pub name: &'static str,
    pub amount: f64,
    pub unit: &'static str,
}

/// The ingredients for `volume_ml` millilitres of medium `idx` of [`MEDIA`], plus agar when
/// chosen. The per-litre recipes scale linearly with the volume.
pub fn medium_recipe(idx: usize, volume_ml: f64, agar: Agar) -> Result<Vec<Ingredient>, &'static str> {
    let medium = MEDIA.get(idx).ok_or("Choose a medium.")?;
    if !(volume_ml >= 10.0 && volume_ml <= 100_000.0) {
        return Err("Enter a medium volume between 10 and 100000 mL.");
    }
    let f = volume_ml / 1000.0;
    let mut out: Vec<Ingredient> = medium.components.iter().map(|c| Ingredient { name: c.name, amount: c.per_liter * f, unit: c.unit }).collect();
    if agar != Agar::None {
        out.push(Ingredient { name: agar.component_name(), amount: agar.grams_per_liter() * f, unit: "g" });
    }
    Ok(out)
}

/// One row of the antibiotic table (Appendix 2, Table A2-1).
pub struct Antibiotic {
    /// Name (also the translation key).
    pub name: &'static str,
    /// Stock solution as given in Table A2-1 (also the translation key).
    pub stock: &'static str,
    /// Working concentration for stringent plasmids, µg/mL.
    pub stringent: f64,
    /// Working concentration for relaxed plasmids, µg/mL.
    pub relaxed: f64,
}

/// Commonly used antibiotic solutions (Table A2-1).
pub const ANTIBIOTICS: &[Antibiotic] = &[
    Antibiotic { name: "Ampicillin", stock: "50 mg/mL in H₂O", stringent: 20.0, relaxed: 50.0 },
    Antibiotic { name: "Carbenicillin", stock: "50 mg/mL in H₂O", stringent: 20.0, relaxed: 60.0 },
    Antibiotic { name: "Chloramphenicol", stock: "34 mg/mL in ethanol", stringent: 25.0, relaxed: 170.0 },
    Antibiotic { name: "Kanamycin", stock: "10 mg/mL in H₂O", stringent: 10.0, relaxed: 50.0 },
    Antibiotic { name: "Streptomycin", stock: "10 mg/mL in H₂O", stringent: 10.0, relaxed: 50.0 },
    Antibiotic { name: "Tetracycline", stock: "5 mg/mL in ethanol", stringent: 10.0, relaxed: 50.0 },
];

/// The footnotes of Table A2-1.
pub const ANTIBIOTIC_NOTES: [&str; 2] = [
    "Magnesium ions antagonize tetracycline: use a medium without Mg²⁺ (e.g. LB medium).",
    "Filter-sterilize stocks in H₂O through a 0.22-µm filter; ethanol stocks need no sterilization.",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn amount<'a>(r: &'a [Ingredient], name: &str) -> &'a Ingredient {
        r.iter().find(|i| i.name == name).unwrap_or_else(|| panic!("no ingredient {} in {:?}", name, r))
    }

    #[test]
    fn media_recipes_match_the_appendix_at_one_litre() {
        let lb = medium_recipe(0, 1000.0, Agar::None).unwrap();
        assert_eq!(lb.len(), 3);
        assert_eq!((amount(&lb, "Tryptone").amount, amount(&lb, "Tryptone").unit), (10.0, "g"));
        assert_eq!(amount(&lb, "Yeast extract").amount, 5.0);
        assert_eq!(amount(&lb, "NaCl").amount, 10.0);
        // SOB: 10 mL 250 mM KCl and 5 mL 2 M MgCl2 per litre; SOC adds 20 mL 1 M glucose
        let sob = medium_recipe(2, 1000.0, Agar::None).unwrap();
        assert_eq!(amount(&sob, "Tryptone").amount, 20.0);
        assert_eq!(amount(&sob, "NaCl").amount, 0.5);
        assert_eq!(amount(&sob, "KCl (250 mM)").amount, 10.0);
        assert_eq!(amount(&sob, "MgCl₂ (2 M, add before use)").amount, 5.0);
        let soc = medium_recipe(3, 1000.0, Agar::None).unwrap();
        assert_eq!(soc.len(), 6);
        assert_eq!(amount(&soc, "Glucose (1 M)").amount, 20.0);
        // Terrific Broth: 12 g tryptone, 24 g yeast extract, 4 mL glycerol, 100 mL phosphate buffer
        let tb = medium_recipe(4, 1000.0, Agar::None).unwrap();
        assert_eq!((amount(&tb, "Tryptone").amount, amount(&tb, "Yeast extract").amount), (12.0, 24.0));
        assert_eq!(amount(&tb, "Glycerol").amount, 4.0);
        assert_eq!(amount(&tb, "Phosphate buffer (0.17 M KH₂PO₄, 0.72 M K₂HPO₄)").amount, 100.0);
        // NZCYM / NZYM / NZM differ only in casamino acids and yeast extract
        let nzcym = medium_recipe(5, 1000.0, Agar::None).unwrap();
        let nzym = medium_recipe(6, 1000.0, Agar::None).unwrap();
        let nzm = medium_recipe(7, 1000.0, Agar::None).unwrap();
        assert_eq!((nzcym.len(), nzym.len(), nzm.len()), (5, 4, 3));
        assert_eq!(amount(&nzcym, "Casamino acids").amount, 1.0);
        assert_eq!(amount(&nzcym, "MgSO₄·7H₂O").amount, 2.0);
        assert_eq!(amount(&nzym, "NZ-amine").amount, 10.0);
        assert!(!nzym.iter().any(|i| i.name == "Casamino acids"));
        assert!(!nzm.iter().any(|i| i.name == "Yeast extract"));
        // M9: 200 mL 5× salts, 2 mL 1 M MgSO4, 20 mL 20 % glucose, 0.1 mL 1 M CaCl2
        let m9 = medium_recipe(8, 1000.0, Agar::None).unwrap();
        assert_eq!(amount(&m9, "5× M9 salts").amount, 200.0);
        assert_eq!(amount(&m9, "MgSO₄ (1 M)").amount, 2.0);
        assert_eq!(amount(&m9, "Glucose (20 %)").amount, 20.0);
        assert_eq!(amount(&m9, "CaCl₂ (1 M)").amount, 0.1);
        // GYT: 10 % glycerol = 100 mL, 0.125 % yeast extract = 1.25 g, 0.25 % tryptone = 2.5 g
        let gyt = medium_recipe(9, 1000.0, Agar::None).unwrap();
        assert_eq!((amount(&gyt, "Glycerol").amount, amount(&gyt, "Yeast extract").amount, amount(&gyt, "Tryptone").amount), (100.0, 1.25, 2.5));
        assert_eq!(MEDIA.len(), 10);
    }

    #[test]
    fn recipes_scale_with_volume_and_add_agar() {
        // 500 mL of LB: half of every amount
        let lb = medium_recipe(0, 500.0, Agar::None).unwrap();
        assert_eq!(amount(&lb, "Tryptone").amount, 5.0);
        assert_eq!(amount(&lb, "NaCl").amount, 5.0);
        // 100 mL of LB with agar for plates: 1 g tryptone, 1.5 g agar
        let plate = medium_recipe(0, 100.0, Agar::Plates).unwrap();
        assert_eq!(plate.len(), 4);
        assert_eq!(amount(&plate, "Tryptone").amount, 1.0);
        assert_eq!(amount(&plate, "Agar (plates)").amount, 1.5);
        assert_eq!(amount(&plate, "Agar (plates)").unit, "g");
        // top agar: 7 g per litre → 0.7 g in 100 mL
        let top = medium_recipe(0, 100.0, Agar::Top).unwrap();
        assert!((amount(&top, "Agar (top agar)").amount - 0.7).abs() < 1e-9, "{}", amount(&top, "Agar (top agar)").amount);
        assert_eq!(Agar::ALL.map(|a| a.grams_per_liter()), [0.0, 15.0, 7.0]);
        // 2 L of SOB: 20 mL KCl and 10 mL MgCl2
        let sob2 = medium_recipe(2, 2000.0, Agar::None).unwrap();
        assert_eq!(amount(&sob2, "KCl (250 mM)").amount, 20.0);
        assert_eq!(amount(&sob2, "MgCl₂ (2 M, add before use)").amount, 10.0);
    }

    #[test]
    fn bad_medium_or_volume_is_rejected() {
        assert_eq!(medium_recipe(0, 5.0, Agar::None).unwrap_err(), "Enter a medium volume between 10 and 100000 mL.");
        assert_eq!(medium_recipe(0, f64::NAN, Agar::None).unwrap_err(), "Enter a medium volume between 10 and 100000 mL.");
        assert_eq!(medium_recipe(0, 200_000.0, Agar::None).unwrap_err(), "Enter a medium volume between 10 and 100000 mL.");
        assert_eq!(medium_recipe(99, 1000.0, Agar::None).unwrap_err(), "Choose a medium.");
    }

    #[test]
    fn antibiotic_table_matches_table_a2_1() {
        let row = |name: &str| ANTIBIOTICS.iter().find(|a| a.name == name).unwrap_or_else(|| panic!("no antibiotic {}", name));
        assert_eq!((row("Ampicillin").stock, row("Ampicillin").stringent, row("Ampicillin").relaxed), ("50 mg/mL in H₂O", 20.0, 50.0));
        assert_eq!((row("Carbenicillin").stock, row("Carbenicillin").stringent, row("Carbenicillin").relaxed), ("50 mg/mL in H₂O", 20.0, 60.0));
        assert_eq!((row("Chloramphenicol").stock, row("Chloramphenicol").stringent, row("Chloramphenicol").relaxed), ("34 mg/mL in ethanol", 25.0, 170.0));
        assert_eq!((row("Kanamycin").stock, row("Kanamycin").stringent, row("Kanamycin").relaxed), ("10 mg/mL in H₂O", 10.0, 50.0));
        assert_eq!((row("Streptomycin").stock, row("Streptomycin").stringent, row("Streptomycin").relaxed), ("10 mg/mL in H₂O", 10.0, 50.0));
        assert_eq!((row("Tetracycline").stock, row("Tetracycline").stringent, row("Tetracycline").relaxed), ("5 mg/mL in ethanol", 10.0, 50.0));
        assert_eq!(ANTIBIOTICS.len(), 6);
        assert!(ANTIBIOTIC_NOTES[0].contains("tetracycline"));
    }
}
