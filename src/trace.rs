//! Sanger sequencing traces: SCF and ABI (ABIF `.ab1`/`.fsa`) chromatogram parsers and helpers.
//!
//! SCF: two layouts are read. Some SCF writers store the four fluorescence channels as 16-bit
//! big-endian *delta* values (every sample is the change from the previous one, planar
//! A/C/G/T) followed by a table of peak positions and the called bases. Classic SCF 2.x
//! files store absolute sample values and 12-byte base records instead. Both layouts are
//! recognised, and the encoding of the channels (delta or absolute) is chosen by checking
//! which decoding agrees best with the called bases at the peak positions.
//!
//! ABI: an ABIF file has a root directory entry at byte 6 that points at a table of 28-byte
//! entries (tag name, number, element type and size, count, data size, data offset). Small
//! values (four bytes or fewer) are stored inline in the entry itself. The called bases are
//! `PBAS(1)`, their peaks `PLOC(1)`, the Phred quality values `PCON(1)`, the four fluorescence
//! channels `DATA(9..12)` and the dye order `FWO_(1)` (for example `GATC`: channel 0 is G).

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

/// True when `bytes` starts with the ABIF magic used by ABI sequencing traces.
pub fn is_abi(bytes: &[u8]) -> bool {
    bytes.len() >= 128 && &bytes[0..4] == b"ABIF"
}

fn abi_u32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// One directory entry of an ABIF file. The first four bytes are the tag name.
#[derive(Clone, Copy)]
struct AbiTag<'a> {
    name: &'a [u8],
    number: u32,
    etype: u16,
    esize: u16,
    count: u32,
    entry: &'a [u8],
}

impl<'a> AbiTag<'a> {
    fn parse(e: &'a [u8]) -> Option<AbiTag<'a>> {
        if e.len() < 28 {
            return None;
        }
        Some(AbiTag {
            name: &e[0..4],
            number: abi_u32(&e[4..8]),
            etype: u16::from_be_bytes([e[8], e[9]]),
            esize: u16::from_be_bytes([e[10], e[11]]),
            count: abi_u32(&e[12..16]),
            entry: &e[..28],
        })
    }

    /// Payload bytes. Values of four bytes or fewer live inside the entry itself.
    fn data(self, bytes: &'a [u8]) -> Option<&'a [u8]> {
        let dsize = abi_u32(&self.entry[16..20]) as usize;
        if dsize == 0 {
            return None;
        }
        if dsize <= 4 {
            return self.entry.get(20..20 + dsize);
        }
        let off = abi_u32(&self.entry[20..24]) as usize;
        let end = off.checked_add(dsize)?;
        bytes.get(off..end)
    }

    /// Payload as big-endian integers (the numeric element types ABIF uses for traces).
    fn ints(self, bytes: &[u8]) -> Option<Vec<i32>> {
        let data = self.data(bytes)?;
        let n = self.count as usize;
        let es = self.esize as usize;
        if n == 0 || es == 0 || data.len() < n.checked_mul(es)? {
            return None;
        }
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let b = &data[i * es..i * es + es];
            let v = match (self.etype, es) {
                (4, 2) => i16::from_be_bytes([b[0], b[1]]) as i32,
                (3, 2) => u16::from_be_bytes([b[0], b[1]]) as i32,
                (5, 4) => i32::from_be_bytes([b[0], b[1], b[2], b[3]]),
                (1, 1) => b[0] as i8 as i32,
                (2, 1) => b[0] as i32,
                _ => return None,
            };
            out.push(v);
        }
        Some(out)
    }
}

fn abi_find<'a>(tags: &[AbiTag<'a>], name: &[u8], number: u32) -> Option<AbiTag<'a>> {
    tags.iter().copied().find(|t| t.name == name && t.number == number)
}

/// The 24 ways to pair the four bases with the four fluorescence channels.
fn abi_permutations() -> Vec<[usize; 4]> {
    let mut out = Vec::with_capacity(24);
    for a in 0..4 {
        for b in 0..4 {
            if b == a {
                continue;
            }
            for c in 0..4 {
                if c == a || c == b {
                    continue;
                }
                for d in 0..4 {
                    if d == a || d == b || d == c {
                        continue;
                    }
                    out.push([a, b, c, d]);
                }
            }
        }
    }
    out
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

/// Parse an ABI chromatogram (ABIF, `.ab1`/`.fsa`) into trace data.
///
/// The called bases are `PBAS(1)` and their peak positions `PLOC(1)`. The four fluorescence
/// channels are `DATA(9..12)`; their order follows the filter wheel string `FWO_(1)` (for example
/// `GATC`: channel 0 is G, 1 is A, 2 is T, 3 is C). When that tag is missing, the channel order
/// is the one that agrees best with the called bases. `PCON(1)` holds the Phred quality values
/// when the file has them (some runs store only zeros); otherwise the peak height is used.
pub fn parse_abi(bytes: &[u8]) -> Result<TraceData, String> {
    if !is_abi(bytes) {
        return Err("Not an ABI trace file".to_string());
    }
    let file_version = u16::from_be_bytes([bytes[4], bytes[5]]);
    // the root directory entry ("tdir") sits at bytes 6..34 of the header
    let esize = u16::from_be_bytes([bytes[16], bytes[17]]) as usize;
    let count = abi_u32(&bytes[18..22]) as usize;
    let dir_off = abi_u32(&bytes[26..30]) as usize;
    if esize < 28 || count == 0 || count > 100_000 {
        return Err("ABI directory is damaged".to_string());
    }
    let dir_size = count.checked_mul(esize).ok_or("ABI directory is too large")?;
    let dir_end = dir_off.checked_add(dir_size).ok_or("ABI directory is out of range")?;
    if dir_end > bytes.len() {
        return Err("ABI directory is truncated".to_string());
    }
    let mut tags: Vec<AbiTag> = Vec::with_capacity(count);
    for i in 0..count {
        let off = dir_off + i * esize;
        if let Some(t) = AbiTag::parse(&bytes[off..off + esize]) {
            tags.push(t);
        }
    }

    // base calls and peak positions (the forward read is number 1; fall back to number 2)
    let read = |tag: &[u8]| -> Option<(Vec<u8>, Vec<i32>)> {
        let pbas = abi_find(&tags, tag, 1).or_else(|| abi_find(&tags, tag, 2))?;
        let letters = pbas.data(bytes)?;
        if letters.is_empty() || !letters.iter().all(|b| b.is_ascii_alphabetic() || *b == b'*') {
            return None;
        }
        let ploc = abi_find(&tags, b"PLOC", pbas.number)?;
        let locs = ploc.ints(bytes)?;
        if locs.len() != letters.len() {
            return None;
        }
        Some((letters.to_vec(), locs))
    };
    let Some((letters, locs)) = read(b"PBAS") else {
        return Err("ABI trace has no base calls".to_string());
    };
    let bases = letters.len();
    let called: Vec<u8> = letters.iter().map(|&b| normalise_call(b)).collect();

    // the four fluorescence channels
    let mut raw_ints: [Vec<i32>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for (k, ch) in raw_ints.iter_mut().enumerate() {
        let t = abi_find(&tags, b"DATA", 9 + k as u32).ok_or("ABI trace has no signal data")?;
        *ch = t.ints(bytes).ok_or("ABI trace signal data could not be read")?;
    }
    let samples = raw_ints[0].len();
    if samples == 0 || samples > 20_000_000 {
        return Err("ABI trace contains no signal data".to_string());
    }
    if raw_ints.iter().any(|ch| ch.len() != samples) {
        return Err("ABI trace channels differ in length".to_string());
    }
    let mut peaks = Vec::with_capacity(bases);
    let mut prev: Option<i32> = None;
    for &p in &locs {
        if p < 0 || p as usize >= samples {
            return Err("ABI peak positions are out of range".to_string());
        }
        if let Some(pv) = prev {
            if p < pv {
                return Err("ABI peak positions are not in order".to_string());
            }
        }
        prev = Some(p);
        peaks.push(p as usize);
    }

    let mut raw: [Vec<f32>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for k in 0..4 {
        raw[k] = raw_ints[k].iter().map(|&v| (v as f32).max(0.0)).collect();
    }

    // channel order: FWO_ names the base of channels 0..4 in turn ("GATC" on ABI sequencers)
    let mut order: Option<[usize; 4]> = None;
    if let Some(dye) = abi_find(&tags, b"FWO_", 1).and_then(|t| t.data(bytes)) {
        if dye.len() == 4 {
            let mut ord = [usize::MAX; 4];
            let mut ok = true;
            for (ch, &b) in dye.iter().enumerate() {
                match channel_of(b) {
                    Some(k) if ord[k] == usize::MAX => ord[k] = ch,
                    _ => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok && ord.iter().all(|&k| k < 4) {
                order = Some(ord);
            }
        }
    }
    let order = order.unwrap_or_else(|| {
        // no readable dye order: pick the channel-to-base mapping that agrees best with the calls
        let mut best = [0usize, 1, 2, 3];
        let mut best_agr = -1.0f32;
        for perm in abi_permutations() {
            let ordered: [Vec<f32>; 4] = [raw[perm[0]].clone(), raw[perm[1]].clone(), raw[perm[2]].clone(), raw[perm[3]].clone()];
            let agr = agreement(&ordered, &peaks, &called);
            if agr > best_agr {
                best_agr = agr;
                best = perm;
            }
        }
        best
    });
    let mut channels: [Vec<f32>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for k in 0..4 {
        channels[k] = raw[order[k]].clone();
    }

    // normalise all four channels by one common maximum so relative heights are kept
    let mut max_v = 0.0f32;
    for ch in channels.iter() {
        for &v in ch {
            if v > max_v {
                max_v = v;
            }
        }
    }
    if max_v <= 0.0 {
        return Err("ABI trace has no signal".to_string());
    }
    for ch in channels.iter_mut() {
        for v in ch.iter_mut() {
            *v = (*v / max_v).clamp(0.0, 1.0);
        }
    }

    // Phred quality values from PCON when present (some files store only zeros there)
    let mut quality: Vec<u8> = Vec::new();
    if let Some(conf) = abi_find(&tags, b"PCON", 1).or_else(|| abi_find(&tags, b"PCON", 2)).and_then(|t| t.data(bytes)) {
        if conf.len() == bases && conf.iter().any(|&q| q > 0) {
            quality = conf.iter().map(|&q| q.min(100)).collect();
        }
    }
    if quality.len() != bases {
        quality.clear();
        for (i, &pk) in peaks.iter().enumerate() {
            let h = channel_of(called[i]).map(|k| channels[k][pk]).unwrap_or(0.0);
            quality.push((h * 100.0).round().clamp(1.0, 100.0) as u8);
        }
    }

    let model = abi_find(&tags, b"MODL", 1)
        .and_then(|t| t.data(bytes))
        .map(|d| String::from_utf8_lossy(d).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string())
        .unwrap_or_default();
    let version = if model.is_empty() { format!("ABIF {}", file_version) } else { format!("ABIF {} ({})", file_version, model) };

    Ok(TraceData { samples, channels, peaks, bases: called, quality, clipped_left: 0, clipped_right: 0, version, delta_encoded: false })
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

    /// Build a tiny ABIF file: `bases` called at `spacing`-apart peaks, channels in the dye order
    /// `dye` (`None` leaves FWO_ out), optional Phred values in `pcon`.
    fn abi_bytes(bases: &[u8], spacing: usize, dye: Option<&[u8]>, pcon: Option<&[u8]>) -> Vec<u8> {
        let samples = bases.len() * spacing;
        let raw_bases: &[u8] = dye.unwrap_or(b"ACGT");
        let mut raw: [Vec<i16>; 4] = [vec![10i16; samples], vec![10i16; samples], vec![10i16; samples], vec![10i16; samples]];
        for (i, &b) in bases.iter().enumerate() {
            let pk = i * spacing + spacing / 2;
            let raw_ch = raw_bases.iter().position(|&x| x == b).unwrap();
            raw[raw_ch][pk] = 900;
        }
        let mut entries: Vec<(&[u8; 4], u32, u16, u16, u32, Vec<u8>)> = Vec::new();
        for k in 0..4 {
            let mut d = Vec::new();
            for v in &raw[k] {
                d.extend_from_slice(&v.to_be_bytes());
            }
            entries.push((b"DATA", 9 + k as u32, 4, 2, samples as u32, d));
        }
        entries.push((b"PBAS", 1, 2, 1, bases.len() as u32, bases.to_vec()));
        let mut pl = Vec::new();
        for i in 0..bases.len() {
            pl.extend_from_slice(&((i * spacing + spacing / 2) as u16).to_be_bytes());
        }
        entries.push((b"PLOC", 1, 4, 2, bases.len() as u32, pl));
        if let Some(d) = dye {
            entries.push((b"FWO_", 1, 2, 1, 4, d.to_vec()));
        }
        if let Some(q) = pcon {
            entries.push((b"PCON", 1, 2, 1, q.len() as u32, q.to_vec()));
        }
        abi_file(&entries)
    }

    /// Assemble an ABIF container around directory entries
    /// `(name, number, element type, element size, count, data)`: 128-byte header, the 28-byte
    /// directory entries, then the payloads larger than four bytes.
    fn abi_file(entries: &[(&[u8; 4], u32, u16, u16, u32, Vec<u8>)]) -> Vec<u8> {
        let dir_off = 128usize;
        let esize = 28usize;
        let mut dir = vec![0u8; entries.len() * esize];
        let mut blob_off = dir_off + dir.len();
        let mut blob: Vec<u8> = Vec::new();
        for (i, (name, num, etype, esize_el, count, data)) in entries.iter().enumerate() {
            let e = &mut dir[i * esize..(i + 1) * esize];
            e[0..4].copy_from_slice(*name);
            e[4..8].copy_from_slice(&num.to_be_bytes());
            e[8..10].copy_from_slice(&etype.to_be_bytes());
            e[10..12].copy_from_slice(&esize_el.to_be_bytes());
            e[12..16].copy_from_slice(&count.to_be_bytes());
            e[16..20].copy_from_slice(&(data.len() as u32).to_be_bytes());
            if data.len() <= 4 {
                e[20..20 + data.len()].copy_from_slice(data);
            } else {
                e[20..24].copy_from_slice(&(blob_off as u32).to_be_bytes());
                blob.extend_from_slice(data);
                blob_off += data.len();
            }
        }
        let mut out = Vec::with_capacity(dir_off + dir.len() + blob.len());
        out.extend_from_slice(b"ABIF");
        out.extend_from_slice(&101u16.to_be_bytes());
        // root directory entry: "tdir", number 1, element type 1023, element size 28
        out.extend_from_slice(b"tdir");
        out.extend_from_slice(&1u32.to_be_bytes());
        out.extend_from_slice(&1023u16.to_be_bytes());
        out.extend_from_slice(&(esize as u16).to_be_bytes());
        out.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        out.extend_from_slice(&(dir.len() as u32).to_be_bytes());
        out.extend_from_slice(&(dir_off as u32).to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.resize(dir_off, 0);
        out.extend_from_slice(&dir);
        out.extend_from_slice(&blob);
        out
    }

    #[test]
    fn parses_the_abi_chromatograms_of_the_biosample_collection() {
        let b = crate::biosamples::fixture_bytes("abi/3100.ab1");
        let t = parse_abi(&b).expect("the 3100 trace parses");
        assert_eq!(t.len(), 795);
        assert_eq!(t.samples, 10303);
        assert!(!t.delta_encoded);
        assert!(t.sequence_string().starts_with("CAAGATTGCATTCATGATCTACGATTACTAGCGATTCCAG"), "{}", &t.sequence_string()[..40.min(t.len())]);
        assert_eq!(t.peaks.len(), 795);
        assert!(t.peaks.windows(2).all(|w| w[0] <= w[1]));
        // the dye order GATC: A is channel 1, C is channel 3, G is channel 0, T is channel 2
        let agr = agreement(&t.channels, &t.peaks, &t.bases);
        assert!(agr > 0.85, "channel agreement {agr}");
        assert_eq!(t.quality.len(), 795);
        assert!(t.quality.iter().any(|&q| q > 20), "Phred values are kept: {:?}", &t.quality[..20]);
        assert!(t.quality.iter().all(|&q| q <= 100));
        assert!(t.version.contains("ABIF 101") && t.version.contains("3100"), "{}", t.version);
        let spacing = t.avg_spacing();
        assert!(spacing > 5.0 && spacing < 20.0, "spacing {spacing}");
    }

    #[test]
    fn reads_abi_traces_with_iupac_calls_and_without_quality_values() {
        // 310.ab1 calls ambiguous bases (K, R, Y) and stores only zeros in PCON
        let b = crate::biosamples::fixture_bytes("abi/310.ab1");
        let t = parse_abi(&b).expect("the 310 trace parses");
        assert_eq!(t.len(), 868);
        assert!(t.sequence_string().starts_with("TGATNTTNACNNTTTTGAAN"));
        assert!(!t.sequence_string().chars().any(|c| matches!(c, 'K' | 'R' | 'Y')), "ambiguous calls become N");
        assert_eq!(t.quality.len(), 868);
        assert!(t.quality.iter().all(|&q| (1..=100).contains(&q)), "quality falls back to peak height");
        let agr = agreement(&t.channels, &t.peaks, &t.bases);
        assert!(agr > 0.85, "channel agreement {agr}");
        let b2 = crate::biosamples::fixture_bytes("abi/3730.ab1");
        let t2 = parse_abi(&b2).expect("the 3730 trace parses");
        assert_eq!(t2.len(), 1165);
        assert!(t2.version.contains("3730"), "{}", t2.version);
        assert!(t2.quality.iter().any(|&q| q > 20));
        let agr2 = agreement(&t2.channels, &t2.peaks, &t2.bases);
        assert!(agr2 > 0.85, "channel agreement {agr2}");
    }

    #[test]
    fn rejects_files_that_are_not_readable_abi_traces() {
        let fake = crate::biosamples::fixture_bytes("abi/fake.ab1");
        assert!(!is_abi(&fake));
        assert!(parse_abi(&fake).is_err());
        // test.fsa is an ABIF file without base calls
        let fsa = crate::biosamples::fixture_bytes("abi/test.fsa");
        assert!(is_abi(&fsa));
        let err = parse_abi(&fsa).unwrap_err();
        assert!(err.contains("base calls"), "{}", err);
        let mut junk = vec![0u8; 200];
        junk[0..4].copy_from_slice(b"ABIF");
        assert!(parse_abi(&junk).is_err());
    }

    #[test]
    fn finds_the_channel_order_without_a_dye_tag_and_reads_inline_values() {
        let bases = b"ACGTACGTAC";
        // "GATC" dye order with Phred values
        let pcon: Vec<u8> = (0..bases.len() as u8).map(|i| 20 + i).collect();
        let t = parse_abi(&abi_bytes(bases, 10, Some(b"GATC"), Some(&pcon))).expect("dye-tagged trace parses");
        assert_eq!(t.sequence_string(), "ACGTACGTAC");
        assert_eq!(agreement(&t.channels, &t.peaks, &t.bases), 1.0);
        assert_eq!(t.quality, pcon);
        assert_eq!(t.samples, 100);
        // the same channels without FWO_ are matched to the bases by agreement
        let t2 = parse_abi(&abi_bytes(bases, 10, None, None)).expect("trace without FWO_ parses");
        assert_eq!(t2.sequence_string(), "ACGTACGTAC");
        assert_eq!(agreement(&t2.channels, &t2.peaks, &t2.bases), 1.0);
        assert_eq!(t2.channels[0][t2.peaks[0]], t.channels[0][t.peaks[0]]);
        assert_eq!(t2.quality.len(), 10);
        assert!(t2.quality.iter().all(|&q| q > 0), "quality falls back to peak height");
    }
}
