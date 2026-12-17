//! Local, bounded audio comparison for *review-only* series intro suggestions.
//! This finds a repeated early audio segment, not the meaning of that segment.
//! It never opens files, fetches media, writes markers, or seeks playback.
use std::f32::consts::TAU;

pub const SAMPLE_RATE_HZ: usize = 8_000;
pub const MIN_EPISODES: usize = 3;
pub const MAX_EPISODES: usize = 8;
pub const MAX_DECODE_MS: u64 = 600_000;
pub const MAX_DECODE_SAMPLES: usize = (MAX_DECODE_MS * SAMPLES_PER_MS) as usize;
const SAMPLES_PER_MS: u64 = SAMPLE_RATE_HZ as u64 / 1_000;
pub(crate) const MIN_RUNTIME_MS: u64 = 90_000;
const MAX_RUNTIME_MS: u64 = 24 * 60 * 60_000;
const WINDOW: usize = 1_024;
const HOP: usize = 512;
const HOP_MS: u64 = 64;
const BANDS: usize = 20;
const BAND_EDGES: [usize; BANDS + 1] = [
    80, 115, 155, 200, 255, 320, 400, 490, 590, 710, 850, 1_010, 1_190, 1_400, 1_640, 1_920, 2_240,
    2_600, 3_000, 3_450, 3_950,
];
const MAX_PAIR_CANDIDATES: usize = 48;
const MAX_CONSENSUS: usize = 128;
// Real audio can vary during cuts and fades. Do not chain across a pause.
const GAP_FRAMES: usize = 4;
// Require evidence beyond the end; a prefix boundary can truncate a theme.
const END_CONTEXT_FRAMES: usize = 6;
const MIN_COARSE_PERCENT: usize = 80;
const MIN_REFINED_PERCENT: usize = 76;
const MIN_COSINE: f32 = 0.86;
const MIN_RMS: f32 = 0.0025;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// Only the leading portion of each supplied audio prefix is compared.
    pub max_decode_ms: u64,
    pub min_match_ms: u64,
    pub max_match_ms: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_decode_ms: MAX_DECODE_MS,
            min_match_ms: 8_000,
            max_match_ms: 100_000,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Episode<'a> {
    /// Caller-decoded 8 kHz mono signed PCM, starting at the media time origin.
    pub pcm: &'a [i16],
    /// Media duration, not the length of the shorter audio prefix.
    pub duration_ms: u64,
}

impl Episode<'_> {
    /// Caller may use this bound to stop decoding. Never search the credits.
    pub fn leading_limit_ms(duration_ms: u64, config: &Config) -> u64 {
        config
            .max_decode_ms
            .min(MAX_DECODE_MS)
            .min(duration_ms.saturating_mul(2) / 5)
            .min(duration_ms.saturating_sub(60_000))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// One approximate interval per chosen episode, in input order.
    pub segments: Vec<Segment>,
    /// Worst pair's percentage of agreeing spectral frames, not a probability.
    pub agreement_percent: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Candidate(Suggestion),
    NoMatch,
    Ambiguous,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    EpisodeCount,
    InvalidConfig,
    InvalidEpisode { index: usize },
    DuplicateEpisode { index: usize },
    Cancelled,
}

#[derive(Clone, Copy, Default)]
struct Complex {
    r: f32,
    i: f32,
}

impl Complex {
    #[inline]
    fn mul(self, other: Self) -> Self {
        Self {
            r: self.r * other.r - self.i * other.i,
            i: self.r * other.i + self.i * other.r,
        }
    }

    #[inline]
    fn power(self) -> f32 {
        self.r * self.r + self.i * self.i
    }
}

#[derive(Default)]
struct Shape {
    activity: u32,
    dominant: u32,
    bands: [f32; BANDS],
}

struct Fft {
    input: [Complex; WINDOW],
    reversed: [usize; WINDOW],
    window: [f32; WINDOW],
    twiddle: [Complex; WINDOW / 2],
    band_lut: [Option<usize>; WINDOW / 2 + 1],
}

impl Fft {
    fn new() -> Self {
        Self {
            input: [Complex::default(); WINDOW],
            reversed: std::array::from_fn(|i| i.reverse_bits() >> (usize::BITS - WINDOW.ilog2())),
            window: std::array::from_fn(|i| {
                (1.0 - (TAU * i as f32 / (WINDOW - 1) as f32).cos()) * 0.5
            }),
            twiddle: std::array::from_fn(|i| {
                let (i, r) = (-TAU * i as f32 / WINDOW as f32).sin_cos();
                Complex { r, i }
            }),
            band_lut: std::array::from_fn(|i| {
                let hz = i * SAMPLE_RATE_HZ / WINDOW;
                if hz < BAND_EDGES[0] || hz >= BAND_EDGES[BANDS] {
                    None
                } else {
                    Some(BAND_EDGES.partition_point(|&v| v <= hz) - 1)
                }
            }),
        }
    }

    fn fingerprint(&mut self, pcm: &[i16]) -> Shape {
        let dc = pcm.iter().map(|&v| f32::from(v)).sum::<f32>() / WINDOW as f32;
        let mut energy = 0.;
        for (i, &p) in pcm.iter().enumerate() {
            let s = (f32::from(p) - dc) / 32_768.;
            energy += s * s;
            self.input[self.reversed[i]] = Complex {
                r: self.window[i] * s,
                i: 0.,
            };
        }
        if energy < MIN_RMS * MIN_RMS * WINDOW as f32 {
            return Shape::default();
        }
        let mut len = 2;
        while len <= WINDOW {
            let half = len / 2;
            let stride = WINDOW / len;
            for section in self.input.chunks_exact_mut(len) {
                for j in 0..half {
                    let a = section[j];
                    let b = section[j + half].mul(self.twiddle[j * stride]);
                    section[j] = Complex {
                        r: a.r + b.r,
                        i: a.i + b.i,
                    };
                    section[j + half] = Complex {
                        r: a.r - b.r,
                        i: a.i - b.i,
                    };
                }
            }
            len *= 2;
        }
        let mut bands = [0.0; BANDS];
        for (i, &k) in self.band_lut.iter().enumerate() {
            if let Some(k) = k {
                bands[k] += self.input[i].power();
            }
        }
        let norm = bands.iter().sum::<f32>().sqrt();
        if norm <= f32::EPSILON {
            return Shape::default();
        }
        let Some((index, &peak)) = bands
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
        else {
            return Shape::default();
        };
        // An unstructured, near-flat spectrum isn't useful evidence.
        if peak < 0.105 * norm * norm {
            return Shape::default();
        }
        let mut activity = 0;
        for (i, p) in bands.iter_mut().enumerate() {
            if *p >= peak * 0.14 {
                activity |= 1 << i;
            }
            *p = p.sqrt() / norm;
        }
        Shape {
            activity,
            dominant: 1 << index,
            bands,
        }
    }
}

/// The two words the coarse lag scan reads, packed apart from the 80-byte
/// band vector so that O(frames²) loop stays in cache.
#[derive(Clone, Copy)]
struct Key {
    activity: u32,
    dominant: u32,
}

impl Key {
    fn of(s: &Shape) -> Self {
        Self {
            activity: s.activity,
            dominant: s.dominant,
        }
    }
}

#[inline]
fn keys_match(a: Key, b: Key) -> bool {
    (a.dominant & b.activity != 0)
        && (b.dominant & a.activity != 0)
        && (a.activity ^ b.activity).count_ones() <= 5
}

fn active_match(a: &Shape, b: &Shape) -> bool {
    keys_match(Key::of(a), Key::of(b))
}

fn refined_match(a: &Shape, b: &Shape) -> bool {
    active_match(a, b) && a.bands.iter().zip(b.bands).map(|(a, b)| a * b).sum::<f32>() >= MIN_COSINE
}

#[derive(Clone, Copy, Debug)]
struct Pair {
    lo: usize,
    hi: usize,
    lag: isize,
    quality: u8,
}

impl Pair {
    fn len(self) -> usize {
        self.hi - self.lo
    }

    fn rank(self) -> usize {
        self.len() * usize::from(self.quality)
    }

    fn near(self, b: Self) -> bool {
        let overlap = self.hi.min(b.hi).saturating_sub(self.lo.max(b.lo));
        overlap * 5 >= self.len().max(b.len()) * 4 && self.lag.abs_diff(b.lag) <= 2
    }
}

#[derive(Default)]
struct Run {
    lo: usize,
    end: usize,
    hits: usize,
}

impl Run {
    fn add(&mut self, i: usize) {
        if self.hits == 0 {
            self.lo = i;
        }
        self.end = i + 1;
        self.hits += 1;
    }
}

#[derive(Clone, Default)]
struct PairList {
    items: Vec<Pair>,
    crowded: bool,
    too_long: bool,
}

impl PairList {
    fn add(&mut self, p: Pair) {
        if let Some(i) = self.items.iter().position(|&a| a.near(p)) {
            if p.rank() > self.items[i].rank() {
                self.items[i] = p;
            }
            return;
        }
        if self.items.len() >= MAX_PAIR_CANDIDATES {
            self.crowded = true;
        } else {
            self.items.push(p);
        }
    }
}

fn distinctive(shape: &[Shape]) -> bool {
    let mut unique = 0;
    let mut last = 0;
    let mut transitions = 0;
    // Check (roughly) every 260ms to avoid counting one unstable pitch edge
    // as a long dynamic sequence.
    for x in shape.iter().step_by(4) {
        if x.dominant == 0 {
            continue;
        }
        unique |= x.dominant;
        if last != 0 && last != x.dominant {
            transitions += 1;
        }
        last = x.dominant;
    }
    let required = (shape.len() / 40).clamp(4, 12);
    unique.count_ones() >= 4 && transitions >= required
}

fn refine(
    run: Run,
    lag: isize,
    a: &[Shape],
    b: &[Shape],
    min: usize,
    max: usize,
    out: &mut PairList,
) {
    let length = run.end.saturating_sub(run.lo);
    if length < min || 100 * run.hits < MIN_COARSE_PERCENT * length {
        return;
    }
    let offset = (run.lo as isize + lag) as usize;
    let mut lo = None;
    let mut end = 0;
    let mut hits = 0;
    for (i, (x, y)) in a[run.lo..run.end]
        .iter()
        .zip(&b[offset..offset + length])
        .enumerate()
    {
        if refined_match(x, y) {
            lo.get_or_insert(i);
            end = i + 1;
            hits += 1;
        }
    }
    let Some(lo) = lo else {
        return;
    };
    let length = end - lo;
    if length < min || hits * 100 < MIN_REFINED_PERCENT * length {
        return;
    }
    let (lo, hi) = (run.lo + lo, run.lo + end);
    if !distinctive(&a[lo..hi]) {
        return;
    }
    if length > max {
        // A complete duplicate/broadcast repeat has no credible intro bounds.
        out.too_long = true;
        return;
    }
    out.add(Pair {
        lo,
        hi,
        lag,
        quality: (hits * 100 / length) as u8,
    });
}

fn find_pair(
    a: &[Shape],
    b: &[Shape],
    min: usize,
    max: usize,
    keep_going: &impl Fn() -> bool,
) -> Result<PairList, Error> {
    let mut out = PairList::default();
    if a.len() < min || b.len() < min {
        return Ok(out);
    }
    let low = -((a.len() - min) as isize);
    let high = (b.len() - min) as isize;
    let (ka, kb): (Vec<_>, Vec<_>) = (
        a.iter().map(Key::of).collect(),
        b.iter().map(Key::of).collect(),
    );
    for (n, lag) in (low..=high).enumerate() {
        if n % 16 == 0 && !keep_going() {
            return Err(Error::Cancelled);
        }
        let start_a = (-lag).max(0) as usize;
        let start_b = lag.max(0) as usize;
        let mut run = Run::default();
        for (i, (&x, &y)) in ka[start_a..].iter().zip(&kb[start_b..]).enumerate() {
            let pos = start_a + i;
            if keys_match(x, y) {
                run.add(pos);
            } else if run.hits != 0 && pos + 1 - run.end >= GAP_FRAMES {
                refine(std::mem::take(&mut run), lag, a, b, min, max, &mut out);
                if out.crowded || out.too_long {
                    return Ok(out);
                }
            }
        }
        refine(run, lag, a, b, min, max, &mut out);
        if out.crowded || out.too_long {
            return Ok(out);
        }
    }
    Ok(out)
}

#[derive(Clone)]
struct Common {
    lo: usize,
    hi: usize,
    lags: Vec<isize>,
    quality: u8,
}

impl Common {
    fn score(&self) -> usize {
        (self.hi - self.lo) * usize::from(self.quality)
    }

    fn near(&self, b: &Self) -> bool {
        let overlap = self.hi.min(b.hi).saturating_sub(self.lo.max(b.lo));
        overlap * 5 >= (self.hi - self.lo).max(b.hi - b.lo) * 4
            && self
                .lags
                .iter()
                .zip(&b.lags)
                .all(|(a, b)| a.abs_diff(*b) <= 2)
    }
}

// Reject byte-identical decoded beginnings as duplicate evidence.
pub(crate) fn identical_sample_prefix(a: &[i16], b: &[i16]) -> bool {
    let n = a.len().min(b.len());
    n >= SAMPLE_RATE_HZ * 24 && a[..n] == b[..n]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FolderMatch {
    pub(crate) primary: Segment,
    pub(crate) used: usize,
    pub(crate) agreement_percent: u8,
}

/// Prefer the whole bounded group. A special episode can be excluded only
/// after a clean NoMatch, never to override ambiguous evidence. The anchor
/// stays in every subgroup, with at least three independently decoded files.
/// If possible subgroups disagree about the playing episode, show no offer.
pub(crate) fn suggest_from_folder(
    episodes: &[Episode<'_>],
    config: &Config,
    keep_going: impl Fn() -> bool,
) -> Result<Option<FolderMatch>, Error> {
    let proposal = |s: Suggestion, used| {
        s.segments.first().copied().map(|primary| FolderMatch {
            primary,
            used,
            agreement_percent: s.agreement_percent,
        })
    };
    // Each episode is fingerprinted and paired with the anchor at most once,
    // however many subgroups are compared below.
    let mut memo = Memo::new(episodes.len());
    let everyone: Vec<usize> = (0..episodes.len()).collect();
    match suggest_group(episodes, &everyone, config, &keep_going, &mut memo)? {
        Outcome::Candidate(s) => return Ok(proposal(s, episodes.len())),
        Outcome::Ambiguous => return Ok(None),
        Outcome::NoMatch if !(4..=5).contains(&episodes.len()) => return Ok(None),
        Outcome::NoMatch => {}
    }
    let mut agreed: Option<FolderMatch> = None;
    // No combinatorial search. Up to four extra groups, each omitting
    // exactly one non-anchor file, within the caller's wall-clock budget.
    for omitted in 1..episodes.len() {
        if !keep_going() {
            return Err(Error::Cancelled);
        }
        let group: Vec<usize> = everyone.iter().copied().filter(|&i| i != omitted).collect();
        match suggest_group(episodes, &group, config, &keep_going, &mut memo)? {
            Outcome::Ambiguous => return Ok(None),
            Outcome::NoMatch => continue,
            Outcome::Candidate(response) if response.agreement_percent >= 84 => {
                let Some(found) = proposal(response, group.len()) else {
                    continue;
                };
                if let Some(previous) = &mut agreed {
                    if previous.primary.start_ms.abs_diff(found.primary.start_ms) > HOP_MS * 4
                        || previous.primary.end_ms.abs_diff(found.primary.end_ms) > HOP_MS * 4
                    {
                        return Ok(None);
                    }
                    previous.primary.start_ms =
                        previous.primary.start_ms.max(found.primary.start_ms);
                    previous.primary.end_ms = previous.primary.end_ms.min(found.primary.end_ms);
                    previous.agreement_percent =
                        previous.agreement_percent.min(found.agreement_percent);
                } else {
                    agreed = Some(found);
                }
            }
            Outcome::Candidate(_) => return Ok(None),
        }
    }
    Ok(agreed
        .filter(|c| c.primary.end_ms.saturating_sub(c.primary.start_ms) >= config.min_match_ms))
}

/// Find a repeated early sequence present in **all** explicitly chosen episodes.
/// Positive detection is only a suggestion: similar theme music, recaps, and
/// title sequences are indistinguishable without review. Ambiguity fails closed.
/// Intervals are approximate at the 64ms fingerprint cadence.
#[cfg(test)]
pub fn suggest_intro(
    episodes: &[Episode<'_>],
    config: &Config,
    keep_going: impl Fn() -> bool,
) -> Result<Outcome, Error> {
    let everyone: Vec<usize> = (0..episodes.len()).collect();
    suggest_group(
        episodes,
        &everyone,
        config,
        &keep_going,
        &mut Memo::new(episodes.len()),
    )
}

/// Per-episode work that doesn't depend on which subgroup is compared:
/// fingerprints (or why an episode is unusable) and each episode's pair
/// search against the anchor, episode 0. Results are deterministic, so
/// reusing them gives the same outcome as recomputing.
struct Memo {
    shapes: Vec<Option<Option<Vec<Shape>>>>,
    pairs: Vec<Option<PairList>>,
}

impl Memo {
    fn new(n: usize) -> Self {
        Self {
            shapes: (0..n).map(|_| None).collect(),
            pairs: (0..n).map(|_| None).collect(),
        }
    }
}

/// `group` lists indices into `all`; `group[0]` must be the anchor, 0.
fn suggest_group(
    all: &[Episode<'_>],
    group: &[usize],
    config: &Config,
    keep_going: &impl Fn() -> bool,
    memo: &mut Memo,
) -> Result<Outcome, Error> {
    debug_assert!(group.first().is_none_or(|&anchor| anchor == 0));
    let episodes: Vec<Episode<'_>> = group.iter().map(|&i| all[i]).collect();
    let episodes = episodes.as_slice();
    if !(MIN_EPISODES..=MAX_EPISODES).contains(&episodes.len()) {
        return Err(Error::EpisodeCount);
    }
    if !(8_000..=MAX_DECODE_MS).contains(&config.max_decode_ms)
        || !(8_000..=config.max_match_ms).contains(&config.min_match_ms)
        || config.max_match_ms > 120_000
        || config.min_match_ms > config.max_decode_ms
        || config.min_match_ms.div_ceil(HOP_MS) > config.max_match_ms / HOP_MS
    {
        return Err(Error::InvalidConfig);
    }
    if !keep_going() {
        return Err(Error::Cancelled);
    }
    let mut prefixes = Vec::with_capacity(episodes.len());
    for (index, e) in episodes.iter().enumerate() {
        if !(MIN_RUNTIME_MS..=MAX_RUNTIME_MS).contains(&e.duration_ms)
            || e.pcm.is_empty()
            || e.pcm.len() > MAX_DECODE_SAMPLES
            || e.pcm.len() as u64 > (e.duration_ms + 1_000) * SAMPLES_PER_MS
        {
            return Err(Error::InvalidEpisode { index });
        }
        let count = (Episode::leading_limit_ms(e.duration_ms, config) * SAMPLES_PER_MS) as usize;
        prefixes.push(&e.pcm[..e.pcm.len().min(count)]);
    }

    let min = config.min_match_ms.div_ceil(HOP_MS) as usize;
    let max = (config.max_match_ms / HOP_MS) as usize;
    let Memo {
        shapes: shape_memo,
        pairs: pair_memo,
    } = memo;
    let mut fft = None;
    for (pcm, &id) in prefixes.iter().zip(group) {
        if shape_memo[id].is_none() {
            let fft = fft.get_or_insert_with(Fft::new);
            let mut f = Vec::with_capacity(pcm.len() / HOP);
            for (i, frame) in pcm.windows(WINDOW).step_by(HOP).enumerate() {
                if i % 16 == 0 && !keep_going() {
                    return Err(Error::Cancelled);
                }
                f.push(fft.fingerprint(frame));
            }
            shape_memo[id] = Some((f.len() >= min && distinctive(&f)).then_some(f));
        }
        if matches!(shape_memo[id], Some(None)) {
            return Ok(Outcome::NoMatch);
        }
    }
    let shapes: Vec<&[Shape]> = group
        .iter()
        .filter_map(|&id| shape_memo[id].as_ref()?.as_deref())
        .collect();

    // Detect repeated exact samples without depending on filenames or persisting a fingerprint.
    // A short matching snippet is not enough to conclude the inputs are duplicates.
    for (i, a) in prefixes.iter().enumerate().skip(1) {
        for b in &prefixes[..i] {
            if !keep_going() {
                return Err(Error::Cancelled);
            }
            if identical_sample_prefix(a, b) {
                return Err(Error::DuplicateEpisode { index: i });
            }
        }
    }

    let mut common = vec![Common {
        lo: 0,
        hi: shapes[0].len(),
        lags: vec![0],
        quality: 100,
    }];
    for (next, &id) in shapes[1..].iter().zip(&group[1..]) {
        let pair = match &pair_memo[id] {
            Some(pair) => pair.clone(),
            None => {
                let pair = find_pair(shapes[0], next, min, max, keep_going)?;
                pair_memo[id] = Some(pair.clone());
                pair
            }
        };
        if pair.crowded || pair.too_long {
            return Ok(Outcome::Ambiguous);
        }
        let mut combined: Vec<Common> = Vec::new();
        for c in &common {
            if !keep_going() {
                return Err(Error::Cancelled);
            }
            for m in &pair.items {
                let lo = c.lo.max(m.lo);
                let hi = c.hi.min(m.hi);
                if hi.saturating_sub(lo) < min {
                    continue;
                }
                let mut lags = c.lags.clone();
                lags.push(m.lag);
                let t = Common {
                    lo,
                    hi,
                    lags,
                    quality: c.quality.min(m.quality),
                };
                if let Some(i) = combined.iter().position(|x| x.near(&t)) {
                    if t.score() > combined[i].score() {
                        combined[i] = t;
                    }
                } else if combined.len() < MAX_CONSENSUS {
                    combined.push(t);
                } else {
                    return Ok(Outcome::Ambiguous);
                }
            }
        }
        if combined.is_empty() {
            return Ok(Outcome::NoMatch);
        }
        common = combined;
    }

    // Recheck agreement on the *actual intersection*, not on a longer pair
    // match whose reliable frames may not be in the shared interval.
    let mut cancelled = false;
    common.retain_mut(|c| {
        if cancelled || !keep_going() {
            cancelled = true;
            return false;
        }
        if c.lags.iter().zip(&shapes).any(|(&lag, shape)| {
            c.hi.checked_add_signed(lag)
                .is_none_or(|end| end + END_CONTEXT_FRAMES > shape.len())
        }) {
            return false;
        }
        if !distinctive(&shapes[0][c.lo..c.hi]) {
            return false;
        }
        let len = c.hi - c.lo;
        for (data, &lag) in shapes.iter().zip(&c.lags).skip(1) {
            if !keep_going() {
                cancelled = true;
                return false;
            }
            let lo = (c.lo as isize + lag) as usize;
            let hits = shapes[0][c.lo..c.hi]
                .iter()
                .zip(&data[lo..lo + len])
                .filter(|(a, b)| refined_match(a, b))
                .count();
            let q = 100 * hits / len;
            if q < MIN_REFINED_PERCENT {
                return false;
            }
            c.quality = c.quality.min(q as u8);
        }
        true
    });
    if cancelled || !keep_going() {
        return Err(Error::Cancelled);
    }
    common.sort_unstable_by_key(|c| std::cmp::Reverse(c.score()));
    let Some(best) = common.first() else {
        return Ok(Outcome::NoMatch);
    };
    if common
        .iter()
        .skip(1)
        .any(|other| !best.near(other) && other.score() * 5 >= best.score() * 4)
    {
        return Ok(Outcome::Ambiguous);
    }

    let at = |frame: usize, lag: isize| ((frame as isize + lag) as u64) * HOP_MS + HOP_MS;
    let segments = best
        .lags
        .iter()
        .zip(episodes)
        .map(|(&lag, e)| Segment {
            start_ms: at(best.lo, lag),
            end_ms: at(best.hi, lag).min(Episode::leading_limit_ms(e.duration_ms, config)),
        })
        .collect();
    Ok(Outcome::Candidate(Suggestion {
        segments,
        agreement_percent: best.quality,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 as u32
        }
    }

    fn at(ms: u64) -> usize {
        (ms * 8) as usize
    }

    fn clip(ms: u64, seed: u64) -> Vec<i16> {
        let pitches: [f32; 22] = [
            101., 137., 191., 224., 278., 330., 383., 446., 550., 650., 768., 924., 1_098., 1_276.,
            1_515., 1_740., 2_037., 2_375., 2_759., 3_157., 3_570., 3_760.,
        ];
        let mut rng = Rng(seed);
        let mut v = Vec::with_capacity(at(ms));
        while v.len() < at(ms) {
            let hz = pitches[rng.next() as usize % pitches.len()];
            let layer = pitches[rng.next() as usize % pitches.len()];
            let note = at(u64::from(200 + rng.next() % 430));
            let phase = rng.next() as f32 * (2.9 / u32::MAX as f32);
            for i in 0..note.min(at(ms) - v.len()) {
                let t = i as f32 / SAMPLE_RATE_HZ as f32;
                let env = ((i.min(note - i) as f32 / 270.).min(1.0)).sqrt();
                let signal = (t * TAU * hz + phase).sin()
                    + 0.31 * (t * TAU * layer + phase * 0.95).sin()
                    + 0.12 * (t * TAU * (hz * 1.63).min(3_898.)).sin();
                v.push((signal * 8_000.0 * env) as i16);
            }
        }
        v
    }

    fn paste(a: &mut [i16], b: &[i16], position: u64, gain: f32, noise: i32, seed: u64) {
        let mut rng = Rng(seed);
        for (x, &v) in a[at(position)..].iter_mut().zip(b) {
            let noise = if noise == 0 {
                0
            } else {
                (rng.next() % (2 * noise + 1) as u32) as i32 - noise
            };
            *x = ((f32::from(v) * gain) as i32 + noise).clamp(-32_768, 32_767) as i16;
        }
    }

    fn episodes(v: &[Vec<i16>], duration_ms: u64) -> Vec<Episode<'_>> {
        v.iter().map(|pcm| Episode { pcm, duration_ms }).collect()
    }

    fn run(v: &[Vec<i16>], duration_ms: u64) -> Outcome {
        suggest_intro(&episodes(v, duration_ms), &Config::default(), || true).unwrap()
    }

    fn verify(candidate: Outcome, offsets: &[u64], length: u64, wiggle: u64) {
        let Outcome::Candidate(s) = candidate else {
            panic!("Expected segment near {offsets:?}; got {candidate:?}");
        };
        assert!(s.agreement_percent >= 84, "{s:?}");
        assert_eq!(s.segments.len(), offsets.len());
        for (span, &start) in s.segments.iter().zip(offsets) {
            assert!(
                span.start_ms.abs_diff(start) <= wiggle,
                "{s:?}, expected start {start}"
            );
            assert!(
                span.end_ms.abs_diff(start + length) <= wiggle,
                "{s:?}, expected end {}",
                start + length
            );
        }
    }

    #[test]
    fn title_sequence_after_a_long_cold_open_beats_a_shared_recap_clip() {
        // Prestige dramas can run nine minutes before the titles, while
        // "previously on" recaps reuse the same short scene in early minutes.
        let titles = clip(40_000, 0x51ce);
        let recap = clip(12_032, 0x9e11);
        let titles_at = [545_024, 431_104, 502_016];
        let recap_at = [30_016, 61_440, 18_048];
        let mut v = [41, 412, 4_121].map(|i| clip(600_000, i));
        for (i, a) in v.iter_mut().enumerate() {
            paste(a, &recap, recap_at[i], 1., 0, 3 + i as u64);
            paste(a, &titles, titles_at[i], 1., 0, 7 + i as u64);
        }
        verify(run(&v, 3_000_000), &titles_at, 40_000, 2 * HOP_MS);
    }

    #[test]
    fn same_theme_at_three_distinct_offsets() {
        let offsets = [7_168, 12_288, 22_784];
        let theme = clip(17_024, 0x7ed21);
        let mut v = [101, 777, 89].map(|i| clip(53_000, i));
        for (i, a) in v.iter_mut().enumerate() {
            paste(a, &theme, offsets[i], 1., 0, i as u64 + 1);
        }
        verify(run(&v, 1_520_000), &offsets, 17_024, 2 * HOP_MS);
    }

    #[test]
    fn a_single_different_opening_does_not_hide_three_agreeing_episodes() {
        let theme = clip(16_000, 6787);
        let mut v = [101, 777, 89, 181].map(|seed| clip(53_000, seed));
        for (i, take) in v.iter_mut().take(3).enumerate() {
            paste(
                take,
                &theme,
                [7_168, 12_288, 22_784][i],
                1.,
                0,
                i as u64 + 1,
            );
        }
        let e = episodes(&v, 1_520_000);
        assert_eq!(
            suggest_intro(&e, &Config::default(), || true).unwrap(),
            Outcome::NoMatch
        );
        let guess = suggest_from_folder(&e, &Config::default(), || true)
            .unwrap()
            .unwrap();
        assert_eq!(guess.used, 3);
        assert!(guess.primary.start_ms.abs_diff(7_168) <= HOP_MS * 3);
        assert!(guess.primary.end_ms.abs_diff(23_168) <= HOP_MS * 3);
        assert!(suggest_from_folder(&e[..2], &Config::default(), || true).is_err());
    }

    #[test]
    fn fallback_never_picks_an_opening_when_subgroups_disagree() {
        let first = clip(12_000, 32);
        let second = clip(14_000, 915);
        let mut v = [101, 777, 89, 181].map(|seed| clip(58_000, seed));
        for (i, take) in v.iter_mut().enumerate() {
            if i != 3 {
                paste(take, &first, [3_200, 9_216, 11_520, 0][i], 1., 0, 1);
            }
            if i != 2 {
                paste(take, &second, [30_720, 34_816, 0, 26_624][i], 1., 0, 2);
            }
        }
        assert!(
            suggest_from_folder(&episodes(&v, 1_520_000), &Config::default(), || true)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn off_grid_offsets_gain_noise_dc_and_a_short_edit() {
        let offsets = [24_317, 7_129, 13_475, 16_518];
        let theme = clip(19_331, 0x17ac6);
        let mut v = [123, 77, 9, 31341].map(|i| clip(52_000, i));
        for (i, a) in v.iter_mut().enumerate() {
            paste(
                a,
                &theme,
                offsets[i],
                [0.27, 0.71, 1.48, 1.81][i],
                160,
                i as u64 + 7,
            );
        }
        for a in &mut v[1][at(offsets[1] + 6_002)..at(offsets[1] + 6_125)] {
            *a = 0;
        }
        for x in &mut v[2] {
            *x = (i32::from(*x) + 777).clamp(-32_768, 32_767) as i16;
        }
        verify(run(&v, 1_520_000), &offsets, 19_331, 4 * HOP_MS);
    }

    #[test]
    fn short_common_sting_is_not_an_intro() {
        let common = clip(3_200, 75);
        let mut v = [33, 77, 129].map(|i| clip(53_000, i));
        for (i, a) in v.iter_mut().enumerate() {
            paste(a, &common, [4_030, 25_998, 18_550][i], 1., 0, 1);
        }
        assert_eq!(run(&v, 1_520_000), Outcome::NoMatch);
    }

    #[test]
    fn unrelated_and_partial_matches_do_not_count_as_three_episodes() {
        let theme = clip(23_170, 0x1a3d3);
        let mut v = [13, 11, 550].map(|i| clip(49_000, i));
        assert_eq!(run(&v, 1_520_000), Outcome::NoMatch);
        paste(&mut v[0], &theme, 8_500, 1., 0, 1);
        paste(&mut v[1], &theme, 8_600, 1., 0, 1);
        assert_eq!(run(&v, 1_520_000), Outcome::NoMatch);
    }

    #[test]
    fn silence_and_stationary_tones_are_not_matches() {
        let mut v = [4, 7, 21].map(|n| vec![0_i16; at(29_000 + n)]);
        assert_eq!(run(&v, 960_000), Outcome::NoMatch);
        for (i, a) in v.iter_mut().enumerate() {
            for (n, s) in a.iter_mut().enumerate() {
                *s = (((n as f32 * TAU * 660.0 / 8_000.0).sin() * (i as f32 + 1.) * 1_500.0)
                    + i as f32 * 51.) as i16;
            }
        }
        assert_eq!(run(&v, 960_000), Outcome::NoMatch);
    }

    #[test]
    fn identical_non_silent_pcm_is_rejected_as_a_duplicate_episode() {
        let one = clip(27_500, 99);
        let v = [one.clone(), one, clip(29_100, 161)];
        assert_eq!(
            suggest_intro(&episodes(&v, 960_000), &Config::default(), || true),
            Err(Error::DuplicateEpisode { index: 1 })
        );
    }

    #[test]
    fn early_intervals_are_bounded_when_one_episode_opens_on_the_theme() {
        let offsets = [0, 8_192, 12_288];
        let theme = clip(19_136, 0x7791);
        let mut v = [118, 15, 307].map(|i| clip(43_000, i));
        for (i, a) in v.iter_mut().enumerate() {
            paste(a, &theme, offsets[i], 1.0, 0, 1);
        }
        verify(run(&v, 145_000), &offsets, 19_136, 2 * HOP_MS);
    }

    #[test]
    fn near_silent_noise_does_not_vote_for_a_match() {
        let tones = clip(32_000, 118);
        let mut v = [1, 45, 100].map(|i| clip(39_000, i));
        let mut rng = Rng(789);
        for dst in &mut v {
            for x in dst.iter_mut() {
                *x = (rng.next() % 100) as i16 - 50;
            }
            paste(dst, &tones, 0, 0.004, 44, 1);
        }
        assert_eq!(run(&v, 1_510_000), Outcome::NoMatch);
    }

    #[test]
    fn a_theme_extending_beyond_any_audio_prefix_has_no_proven_end() {
        let offsets = [7_168, 12_288, 17_408];
        let length = 19_136;
        let theme = clip(length, 0x41ca3);
        let mut v = [3, 7, 97].map(|i| clip(49_000, i));
        for (i, a) in v.iter_mut().enumerate() {
            paste(a, &theme, offsets[i], 1., 0, 11);
        }
        for (tail, wanted) in [(11_382, false), (length + 2_550, true)] {
            let mut eps = episodes(&v, 145_000);
            eps[1].pcm = &v[1][..at(offsets[1] + tail)];
            let actual = suggest_intro(&eps, &Config::default(), || true).unwrap();
            if wanted {
                verify(actual, &offsets, length, 2 * HOP_MS);
            } else {
                assert_eq!(actual, Outcome::NoMatch);
            }
        }
    }

    #[test]
    fn credits_only_are_ignored_even_if_prefix_contains_them() {
        let theme = clip(18_300, 0x98ace);
        let mut v = [50, 75, 112].map(|i| clip(141_000, i));
        for (i, a) in v.iter_mut().enumerate() {
            paste(a, &theme, [118_040, 113_127, 120_981][i], 1., 0, 1);
        }
        assert_eq!(run(&v, 145_000), Outcome::NoMatch);
    }

    #[test]
    fn reused_credits_do_not_displace_a_real_early_candidate() {
        let intro = clip(16_640, 0x83ea);
        let credits = clip(24_000, 0x5179);
        let mut v = [15, 65, 172].map(|i| clip(149_000, i));
        let offsets = [10_240, 17_408, 7_168];
        for (i, a) in v.iter_mut().enumerate() {
            paste(a, &intro, offsets[i], 0.85, 50, 13);
            paste(a, &credits, [119_040, 113_127, 120_981][i], 1., 0, 1);
        }
        verify(run(&v, 150_000), &offsets, 16_640, 3 * HOP_MS);
    }

    #[test]
    fn multiple_early_placements_are_ambiguous() {
        let theme = clip(13_696, 0x10ab5);
        let mut v = [27, 43, 71].map(|i| clip(58_000, i));
        for (i, a) in v.iter_mut().enumerate() {
            paste(a, &theme, [8_192, 12_288, 12_800][i], 1., 0, 1);
        }
        paste(&mut v[1], &theme, 38_400, 1., 0, 1);
        assert_eq!(run(&v, 1_520_000), Outcome::Ambiguous);
    }

    #[test]
    fn two_different_shared_early_sequences_are_ambiguous() {
        let themes = [clip(13_696, 0x10ab5), clip(14_752, 0x82a9b)];
        let mut v = [7, 43, 3].map(|i| clip(62_000, i));
        for (i, a) in v.iter_mut().enumerate() {
            for (j, theme) in themes.iter().enumerate() {
                paste(
                    a,
                    theme,
                    [[8_192, 12_288, 12_800], [34_816, 38_400, 44_800]][j][i],
                    1.,
                    0,
                    1,
                );
            }
        }
        assert_eq!(run(&v, 1_520_000), Outcome::Ambiguous);
    }

    #[test]
    fn input_validation_and_cancellation() {
        let v = [1, 2, 3].map(|i| clip(31_000, i));
        let mut e = episodes(&v, 1_520_000);
        let c = Config::default();
        assert_eq!(
            suggest_intro(&e[..2], &c, || true),
            Err(Error::EpisodeCount)
        );
        assert_eq!(
            suggest_intro(
                &e,
                &Config {
                    max_decode_ms: u64::MAX,
                    ..c
                },
                || true
            ),
            Err(Error::InvalidConfig)
        );
        let oversized = vec![0; at(MAX_DECODE_MS) + 1];
        e[0].pcm = &oversized;
        assert_eq!(
            suggest_intro(&e, &c, || true),
            Err(Error::InvalidEpisode { index: 0 })
        );
        e[0].pcm = &v[0];
        let checks = Cell::new(0);
        assert_eq!(
            suggest_intro(&e, &c, || {
                checks.set(checks.get() + 1);
                checks.get() < 13
            }),
            Err(Error::Cancelled)
        );
        assert_eq!(checks.get(), 13);
        assert_eq!(Episode::leading_limit_ms(120_000, &c), 48_000);
        assert_eq!(Episode::leading_limit_ms(90_000, &c), 30_000);
        assert_eq!(Episode::leading_limit_ms(1_520_000, &c), 600_000);
        assert_eq!(Episode::leading_limit_ms(3_000_000, &c), 600_000);
    }

    #[test]
    fn cancelling_during_lag_search_is_observed() {
        let theme = clip(17_024, 0x731f);
        let mut v = [15, 155, 135].map(|i| clip(31_000, i));
        for a in &mut v {
            paste(a, &theme, 9_000, 1., 0, 1);
        }
        let checks = Cell::new(0);
        // Entry check + 3 Ã— ceil(483 frames / 16) + duplicate checks, then lag checks.
        assert_eq!(
            suggest_intro(&episodes(&v, 1_520_000), &Config::default(), || {
                checks.set(checks.get() + 1);
                checks.get() < 105
            }),
            Err(Error::Cancelled)
        );
        assert_eq!(checks.get(), 105);
    }

    #[test]
    #[ignore = "explicit maximum-depth timing check"]
    fn bound_at_eight_full_scan_windows() {
        let now = std::time::Instant::now();
        let theme = clip(21_504, 0x5187);
        let mut v = [13, 27, 759, 97, 221, 5411, 3211, 799].map(|i| clip(MAX_DECODE_MS, i));
        let offsets = [
            8_192, 12_288, 17_408, 27_520, 42_496, 62_530, 81_800, 163_390,
        ];
        for (i, a) in v.iter_mut().enumerate() {
            paste(
                a,
                &theme,
                offsets[i],
                [0.37, 0.75, 1.0, 1.45][i % 4],
                160,
                17,
            );
        }
        let started = now.elapsed();
        verify(run(&v, 1_250_000), &offsets, 21_504, 4 * HOP_MS);
        eprintln!(
            "synthetic build {:.0} ms; model {:.0} ms",
            started.as_secs_f64() * 1000.,
            (now.elapsed() - started).as_secs_f64() * 1000.
        );
    }
}
