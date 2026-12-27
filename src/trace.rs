//! Sanger sequencing traces (SCF chromatogram files): parser and helpers.
//!
//! Two layouts are read. Some SCF writers store the four fluorescence channels as 16-bit
//! big-endian *delta* values (every sample is the change from the previous one, planar
//! A/C/G/T) followed by a table of peak positions and the called bases. Classic SCF 2.x
//! files store absolute sample values and 12-byte base records instead. Both layouts are
//! recognised, and the encoding of the channels (delta or absolute) is chosen by checking
//! which decoding agrees best with the called bases at the peak positions.

/// Decoded trace data of a Sanger sequencing read.
#[derive(Clone, Debug)]
pub struct TraceData {
    /// Number of samples (data points) per channel.
    pub samples: usize,
    /// Fluorescence channels in the order A, C, G, T, scaled to 0..=1.
    pub channels: [Vec<f32>; 4],
    /// Sample index of the called peak for every base.
    pub peaks: Vec<usize>,
    /// Called bases, uppercase (`N` for ambiguous calls), 5' -> 3'.
    pub bases: Vec<u8>,
    /// Per-base confidence 0..=100: stored probability when the file has one,
    /// otherwise the peak height relative to the strongest peak.
    pub quality: Vec<u8>,
    pub clipped_left: usize,
    pub clipped_right: usize,
    pub version: String,
    pub delta_encoded: bool,
}

/// Channel order used everywhere in the trace code.
pub const CHANNEL_BASES: [u8; 4] = [b'A', b'C', b'G', b'T'];

/// Channel index (0=A, 1=C, 2=G, 3=T) of a base call, if it maps to one of the four dyes.
pub fn channel_of(base: u8) -> Option<usize> {
    match base.to_ascii_uppercase() {
        b'A' => Some(0),
        b'C' => Some(1),
        b'G' => Some(2),
        b'T' | b'U' => Some(3),
        _ => None,
    }
}

fn be_u32(bytes: &[u8], off: usize) -> Option<u32> {
    let s = bytes.get(off..off + 4)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn be_i16(bytes: &[u8], off: usize) -> Option<i16> {
    let s = bytes.get(off..off + 2)?;
    Some(i16::from_be_bytes([s[0], s[1]]))
}

/// True when `bytes` starts with the SCF magic and is long enough for the header.
pub fn is_scf(bytes: &[u8]) -> bool {
    bytes.len() >= 128 && &bytes[0..4] == b".scf"
}

fn is_call_letter(b: u8) -> bool {
    matches!(b.to_ascii_uppercase(), b'A' | b'C' | b'G' | b'T' | b'N')
}

fn normalise_call(b: u8) -> u8 {
    let u = b.to_ascii_uppercase();
    if matches!(u, b'A' | b'C' | b'G' | b'T') {
        u
    } else {
        b'N'
    }
}

/// Layout A (the one used by the bundled sample traces): `bases` u32 peak positions at
/// `bases_off`, a second table of the same size, then `bases` ASCII base letters.
fn bases_layout_table(bytes: &[u8], bases_off: usize, bases: usize, samples: usize) -> Option<(Vec<usize>, Vec<u8>, Vec<u8>)> {
    let table_end = bases_off.checked_add(bases.checked_mul(8)?)?;
    let letters_end = table_end.checked_add(bases)?;
    if letters_end > bytes.len() {
        return None;
    }
    let mut peaks = Vec::with_capacity(bases);
    let mut prev: Option<usize> = None;
    for i in 0..bases {
        let p = be_u32(bytes, bases_off + i * 4)? as usize;
        if p >= samples {
            return None;
        }
        if let Some(pv) = prev {
            if p < pv {
                return None;
            }
        }
        prev = Some(p);
        peaks.push(p);
    }
    let letters = &bytes[table_end..letters_end];
    // Called bases may contain any IUPAC letter; require that they are all letters
    // (classic records would have NUL / binary bytes here).
    if !letters.iter().all(|b| b.is_ascii_alphabetic() || *b == b'*') {
        return None;
    }
    let called: Vec<u8> = letters.iter().map(|&b| normalise_call(b)).collect();
    Some((peaks, called, Vec::new()))
}

/// Layout B (classic SCF): 12-byte base records — u32 peak, u8 probability, 3 spare
/// bytes, u8 base, 3 spare bytes.
fn bases_layout_records(bytes: &[u8], bases_off: usize, bases: usize, samples: usize) -> Option<(Vec<usize>, Vec<u8>, Vec<u8>)> {
    let end = bases_off.checked_add(bases.checked_mul(12)?)?;
    if end > bytes.len() {
        return None;
    }
    let mut peaks = Vec::with_capacity(bases);
    let mut called = Vec::with_capacity(bases);
    let mut quality = Vec::with_capacity(bases);
    for i in 0..bases {
        let r = bases_off + i * 12;
        let p = be_u32(bytes, r)? as usize;
        let prob = bytes[r + 4];
        let base = bytes[r + 8];
        if p >= samples || !is_call_letter(base) {
            return None;
        }
        peaks.push(p);
        called.push(normalise_call(base));
        quality.push(prob.min(100));
    }
    Some((peaks, called, quality))
}

/// Fraction of called bases whose channel carries the highest signal at the peak sample.
fn agreement(channels: &[Vec<f32>; 4], peaks: &[usize], called: &[u8]) -> f32 {
    let mut ok = 0usize;
    let mut tot = 0usize;
    for (&pk, &b) in peaks.iter().zip(called.iter()) {
        let Some(ch) = channel_of(b) else { continue };
        if pk >= channels[0].len() {
            continue;
        }
        let mut best = 0usize;
        let mut best_v = f32::NEG_INFINITY;
        for k in 0..4 {
            if channels[k][pk] > best_v {
                best_v = channels[k][pk];
                best = k;
            }
        }
        tot += 1;
        if best == ch {
            ok += 1;
        }
    }
    if tot == 0 {
        0.0
    } else {
        ok as f32 / tot as f32
    }
}

/// Parse an SCF trace file.
pub fn parse_scf(bytes: &[u8]) -> Result<TraceData, String> {
    if !is_scf(bytes) {
        return Err("Not an SCF trace file".to_string());
    }
    let samples = be_u32(bytes, 4).ok_or("SCF header is truncated")? as usize;
    let samples_off = be_u32(bytes, 8).ok_or("SCF header is truncated")? as usize;
    let bases = be_u32(bytes, 12).ok_or("SCF header is truncated")? as usize;
    let clip_left_raw = be_u32(bytes, 16).unwrap_or(0) as usize;
    let clip_right_raw = be_u32(bytes, 20).unwrap_or(0) as usize;
    let bases_off = be_u32(bytes, 24).ok_or("SCF header is truncated")? as usize;
    let version = String::from_utf8_lossy(&bytes[36..40]).trim_matches('\0').trim().to_string();
    if samples == 0 || bases == 0 || samples > 20_000_000 || bases > samples.max(1) * 4 {
        return Err("SCF file contains no trace data".to_string());
    }
    let sample_bytes = samples.checked_mul(8).ok_or("SCF sample data is too large")?;
    let sample_end = samples_off.checked_add(sample_bytes).ok_or("SCF sample data is out of range")?;
    if sample_end > bytes.len() {
        return Err("SCF sample data is truncated".to_string());
    }

    // Base calls: try the table layout first, then the classic 12-byte records.
    let calls = bases_layout_table(bytes, bases_off, bases, samples)
        .or_else(|| bases_layout_records(bytes, bases_off, bases, samples))
        .ok_or("SCF base calls could not be read")?;
    let (peaks, called, mut quality) = calls;

    // Read the raw 16-bit words of the four planar channels.
    let mut raw: [Vec<i32>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for (k, ch) in raw.iter_mut().enumerate() {
        let start = samples_off + k * samples * 2;
        let mut v = Vec::with_capacity(samples);
        for i in 0..samples {
            v.push(be_i16(bytes, start + i * 2).ok_or("SCF sample data is truncated")? as i32);
        }
        *ch = v;
    }

    // Candidate 1: absolute sample values.
    let mut absolute: [Vec<f32>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for k in 0..4 {
        absolute[k] = raw[k].iter().map(|&v| (v as f32).max(0.0)).collect();
    }
    // Candidate 2: delta-coded samples (running sum).
    let mut delta: [Vec<f32>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for k in 0..4 {
        let mut acc: i64 = 0;
        let mut v = Vec::with_capacity(samples);
        for &d in &raw[k] {
            acc += d as i64;
            v.push(acc.max(0) as f32);
        }
        delta[k] = v;
    }
    let agr_abs = agreement(&absolute, &peaks, &called);
    let agr_delta = agreement(&delta, &peaks, &called);
    let delta_encoded = agr_delta > agr_abs;
    let mut channels = if delta_encoded { delta } else { absolute };

    // Normalise all four channels by one common maximum so relative heights are kept.
    let mut max_v = 0.0f32;
    for ch in channels.iter() {
        for &v in ch {
            if v > max_v {
                max_v = v;
            }
        }
    }
    if max_v <= 0.0 {
        return Err("SCF trace has no signal".to_string());
    }
    for ch in channels.iter_mut() {
        for v in ch.iter_mut() {
            *v = (*v / max_v).clamp(0.0, 1.0);
        }
        if ch.len() != samples {
            ch.resize(samples, 0.0);
        }
    }

    // Peak-height confidence when the file has no probability values.
    if quality.len() != bases {
        quality.clear();
        for (i, &pk) in peaks.iter().enumerate() {
            let h = channel_of(called[i]).map(|k| channels[k][pk]).unwrap_or(0.0);
            quality.push((h * 100.0).round().clamp(1.0, 100.0) as u8);
        }
    }

    let clipped_left = clip_left_raw.min(bases.saturating_sub(1));
    let clipped_right = if clip_right_raw > 0 && clip_right_raw <= bases { clip_right_raw.min(bases - clipped_left) } else { 0 };

    Ok(TraceData { samples, channels, peaks, bases: called, quality, clipped_left, clipped_right, version, delta_encoded })
}

impl TraceData {
    pub fn len(&self) -> usize {
        self.bases.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bases.is_empty()
    }

    /// Called bases as a string.
    pub fn sequence_string(&self) -> String {
        String::from_utf8_lossy(&self.bases).to_string()
    }

    /// Average spacing between called peaks, in samples per base.
    pub fn avg_spacing(&self) -> f32 {
        if self.peaks.len() < 2 {
            return self.samples as f32 / self.len().max(1) as f32;
        }
        let span = self.peaks[self.peaks.len() - 1] as f32 - self.peaks[0] as f32;
        span / (self.peaks.len() - 1) as f32
    }

    /// Height (0..=1) of the called channel at the peak of base `i`.
    pub fn peak_height(&self, i: usize) -> f32 {
        match (self.peaks.get(i), self.bases.get(i)) {
            (Some(&pk), Some(&b)) => channel_of(b).map(|k| self.channels[k].get(pk).copied().unwrap_or(0.0)).unwrap_or(0.0),
            _ => 0.0,
        }
    }

    /// Index of the base whose peak is closest to `sample`.
    pub fn base_at_sample(&self, sample: f32) -> usize {
        let mut best = 0usize;
        let mut best_d = f32::MAX;
        for (i, &pk) in self.peaks.iter().enumerate() {
            let d = (pk as f32 - sample).abs();
            if d < best_d {
                best_d = d;
                best = i;
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_fixtures;

    /// A 100-base called read of the addgene CmR CDS: the trace of a sequencing run.
    fn trace_read() -> Vec<u8> {
        let gene = test_fixtures::cmr_gene();
        let called = test_fixtures::read_with_errors(&gene.seq[40..140], 53);
        test_fixtures::scf_bytes(&called, 12)
    }

    #[test]
    fn parses_a_called_trace_of_a_biosample_gene() {
        let gene = test_fixtures::cmr_gene();
        let called = test_fixtures::read_with_errors(&gene.seq[40..140], 53);
        let t = parse_scf(&trace_read()).expect("the synthetic read parses");
        assert_eq!(t.samples, 100 * 12);
        assert_eq!(t.len(), 100);
        assert!(!t.delta_encoded, "absolute sample values are recognised");
        assert_eq!(t.sequence_string(), String::from_utf8_lossy(&called));
        assert_eq!(&t.sequence_string()[..8], &String::from_utf8_lossy(&called[..8]));
        assert_eq!(t.quality.len(), 100);
        assert!(t.quality.iter().all(|&q| q == 50), "stored probabilities are kept");
        assert!(t.peaks.windows(2).all(|w| w[0] <= w[1]));
        // Channels are normalised and agree with the called bases at most peaks.
        for ch in t.channels.iter() {
            assert_eq!(ch.len(), t.samples);
            assert!(ch.iter().all(|&v| (0.0..=1.0).contains(&v)));
        }
        let max = t.channels.iter().flat_map(|c| c.iter()).fold(0.0f32, |a, &b| a.max(b));
        assert!((max - 1.0).abs() < 1e-4);
        let agr = agreement(&t.channels, &t.peaks, &t.bases);
        assert!(agr > 0.85, "channel agreement {agr}");
        let spacing = t.avg_spacing();
        assert!((spacing - 12.0).abs() < 0.01, "spacing {spacing}");
        assert!(t.clipped_left == 0 && t.clipped_right == 0);
    }

    #[test]
    fn parses_a_read_of_the_pbad30_plasmid_and_maps_calls_to_samples() {
        let pbad = test_fixtures::pbad30();
        let called = test_fixtures::read_with_errors(&pbad.seq[100..220], 41);
        let t = parse_scf(&test_fixtures::scf_bytes(&called, 10)).expect("the synthetic read parses");
        assert_eq!(t.len(), 120);
        assert_eq!(t.sequence_string(), String::from_utf8_lossy(&called));
        assert!(t.base_at_sample(0.0) == 0);
        assert!(t.peak_height(0) > 0.0);
        assert_eq!(t.base_at_sample(t.peaks[10] as f32), 10);
        // Every channel index maps back to its base letter.
        for (k, b) in CHANNEL_BASES.iter().enumerate() {
            assert_eq!(channel_of(*b), Some(k));
        }
        assert_eq!(channel_of(b'N'), None);
    }

    #[test]
    fn rejects_other_files() {
        assert!(parse_scf(b"not a trace").is_err());
        let mut junk = vec![0u8; 200];
        junk[0..4].copy_from_slice(b".scf");
        assert!(parse_scf(&junk).is_err());
    }

    #[test]
    fn parses_classic_record_layout_as_absolute_samples() {
        // Build a tiny SCF 2-style file: 8 samples, 2 bases, absolute 16-bit channels.
        let samples = 8usize;
        let bases = 2usize;
        let mut f = Vec::new();
        f.extend_from_slice(b".scf");
        for v in [samples as u32, 128, bases as u32, 0, 0, 128 + samples as u32 * 8, 0, 0] {
            f.extend_from_slice(&v.to_be_bytes());
        }
        f.extend_from_slice(b"2.00");
        f.resize(128, 0);
        // planar channels: A, C, G, T
        for k in 0..4 {
            for i in 0..samples {
                let mut v: i16 = 10;
                if (k == 2 && i == 2) || (k == 3 && i == 6) {
                    v = 900;
                }
                f.extend_from_slice(&v.to_be_bytes());
            }
        }
        // 12-byte records: peak 2 = G, peak 6 = T
        for (peak, prob, base) in [(2u32, 55u8, b'G'), (6, 48, b'T')] {
            f.extend_from_slice(&peak.to_be_bytes());
            f.push(prob);
            f.extend_from_slice(&[0, 0, 0]);
            f.push(base);
            f.extend_from_slice(&[0, 0, 0]);
        }
        let t = parse_scf(&f).expect("classic layout parses");
        assert!(!t.delta_encoded);
        assert_eq!(t.len(), 2);
        assert_eq!(t.sequence_string(), "GT");
        assert_eq!(t.quality, vec![55, 48]);
        assert_eq!(t.peaks, vec![2, 6]);
    }
}
