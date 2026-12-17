//! Construct a bounded presentation-time index from a normal, non-fragmented
//! single-video ISO BMFF file. Storage is local, in memory only. No decoding or
//! scanning media payloads. The decoder still verifies every fast seek.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

const MOOV_LIMIT: u64 = 16 * 1024 * 1024;
const MAX_FRAMES: usize = 1_600_000;
const MAX_BOXES: usize = 4096;

pub struct Index {
    presentation: Vec<i64>,
    scale: f64,
    sync: Vec<i64>,
    reorder: i64,
}

#[derive(Clone, Copy)]
struct Atom<'a> {
    kind: [u8; 4],
    body: &'a [u8],
}
fn u32_at(data: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(i..i + 4)?.try_into().ok()?))
}
fn u64_at(data: &[u8], i: usize) -> Option<u64> {
    Some(u64::from_be_bytes(data.get(i..i + 8)?.try_into().ok()?))
}
fn version(data: &[u8]) -> Option<u8> {
    let version = *data.first()?;
    (version <= 1).then_some(version)
}
fn header(bytes: &[u8], rest: u64) -> Option<(u64, u64, [u8; 4])> {
    let kind = bytes.get(4..8)?.try_into().ok()?;
    let (size, head) = match u32_at(bytes, 0)? {
        0 => (rest, 8),
        1 => (u64_at(bytes, 8)?, 16),
        n => (n as u64, 8),
    };
    (size >= head && size <= rest).then_some((size, head, kind))
}
fn children(mut bytes: &[u8]) -> Option<Vec<Atom<'_>>> {
    let mut out = Vec::new();
    while !bytes.is_empty() {
        if out.len() >= MAX_BOXES {
            return None;
        }
        let (size, start, kind) = header(bytes, bytes.len() as u64)?;
        let (this, next) = bytes.split_at(usize::try_from(size).ok()?);
        out.push(Atom {
            kind,
            body: this.get(start as usize..)?,
        });
        bytes = next;
    }
    Some(out)
}
fn child<'a>(nodes: &[Atom<'a>], key: &[u8; 4]) -> Option<&'a [u8]> {
    let mut found = nodes.iter().filter(|a| a.kind == *key);
    let result = found.next()?.body;
    found.next().is_none().then_some(result)
}
fn rows<const LEN: usize>(data: &[u8]) -> Option<&[[u8; LEN]]> {
    let n = usize::try_from(u32_at(data, 4)?).ok()?;
    let end = 8usize.checked_add(n.checked_mul(LEN)?)?;
    if data.len() != end {
        return None;
    }
    let (rows, rem) = data.get(8..)?.as_chunks::<LEN>();
    (rows.len() == n && rem.is_empty()).then_some(rows)
}
fn edit_start(track: &[Atom<'_>]) -> Option<i64> {
    if !track.iter().any(|b| b.kind == *b"edts") {
        return Some(0);
    }
    let edits = children(child(track, b"edts")?)?;
    let elst = child(&edits, b"elst")?;
    match version(elst)? {
        0 => {
            let [row] = rows::<12>(elst)? else {
                return None;
            };
            let offset = i32::from_be_bytes(row[4..8].try_into().ok()?);
            (row[8..] == [0, 1, 0, 0] && offset >= 0).then_some(i64::from(offset))
        }
        1 => {
            let [row] = rows::<20>(elst)? else {
                return None;
            };
            let offset = i64::from_be_bytes(row[8..16].try_into().ok()?);
            (row[16..] == [0, 1, 0, 0] && offset >= 0).then_some(offset)
        }
        _ => None,
    }
}
impl Index {
    pub fn load(path: &Path, cancelled: impl Fn() -> bool) -> Option<Self> {
        if cancelled() {
            return None;
        }
        if !crate::media::extension(path, &["mp4", "m4v", "mov", "3gp", "3g2", "qt", "f4v"]) {
            return None;
        }
        let mut f = File::open(path).ok()?;
        let total = f.metadata().ok()?.len();
        let mut pos = 0;
        let mut moov = None;
        for _ in 0..MAX_BOXES {
            if cancelled() {
                return None;
            }
            let left = total.checked_sub(pos)?;
            if left == 0 {
                break;
            }
            let n = left.min(16) as usize;
            let mut head = [0; 16];
            f.seek(SeekFrom::Start(pos)).ok()?;
            f.read_exact(&mut head[..n]).ok()?;
            let (size, start, kind) = header(&head[..n], left)?;
            if kind == *b"moof" || kind == *b"mfra" {
                return None;
            }
            if kind == *b"moov" {
                if size > MOOV_LIMIT || moov.is_some() {
                    return None;
                }
                f.seek(SeekFrom::Start(pos.checked_add(start)?)).ok()?;
                let mut bytes = vec![0; usize::try_from(size - start).ok()?];
                for chunk in bytes.chunks_mut(256 * 1024) {
                    if cancelled() {
                        return None;
                    }
                    f.read_exact(chunk).ok()?;
                }
                moov = Some(bytes);
            }
            pos = pos.checked_add(size)?;
        }
        (pos == total).then_some(())?;
        Self::from_moov_cancellable(&moov?, &cancelled)
    }
    #[cfg(test)]
    fn from_moov(input: &[u8]) -> Option<Self> {
        Self::from_moov_cancellable(input, &|| false)
    }

    fn from_moov_cancellable(input: &[u8], cancelled: &impl Fn() -> bool) -> Option<Self> {
        if cancelled() {
            return None;
        }
        let movie = children(input)?;
        if movie.iter().any(|b| b.kind == *b"mvex") {
            return None;
        }
        let mut pick = None;
        for tk in movie.into_iter().filter(|b| b.kind == *b"trak") {
            let track = children(tk.body)?;
            let media = children(child(&track, b"mdia")?)?;
            let typ = child(&media, b"hdlr")?.get(8..12)?;
            if typ != b"vide" {
                continue;
            }
            if pick.is_some() {
                return None;
            }
            pick = Some((edit_start(&track)?, media));
        }
        let (start, media) = pick?;
        let mdhd = child(&media, b"mdhd")?;
        let scale = u32_at(mdhd, if version(mdhd)? == 0 { 12 } else { 20 })?;
        if scale == 0 {
            return None;
        }
        let mi = children(child(&media, b"minf")?)?;
        let table = children(child(&mi, b"stbl")?)?;
        let stts = child(&table, b"stts")?;
        if version(stts)? != 0 {
            return None;
        }
        let timing = rows::<8>(stts)?;
        let count = timing.iter().try_fold(0usize, |total, row| {
            total.checked_add(usize::try_from(u32_at(row, 0)?).ok()?)
        })?;
        if !(2..=MAX_FRAMES).contains(&count) {
            return None;
        }
        let mut presentation = Vec::with_capacity(count);
        let mut ts = 0i64;
        for row in timing {
            let frames = u32_at(row, 0)?;
            let step = i64::from(u32_at(row, 4)?);
            if step == 0 {
                return None;
            }
            for _ in 0..frames {
                if presentation.len() % 4096 == 0 && cancelled() {
                    return None;
                }
                presentation.push(ts);
                ts = ts.checked_add(step)?;
            }
        }
        let mut reorder = 0_i64;
        if table.iter().any(|b| b.kind == *b"ctts") {
            let offsets = child(&table, b"ctts")?;
            let vers = version(offsets)?;
            let mut consumed = 0;
            for row in rows::<8>(offsets)? {
                let end = consumed + usize::try_from(u32_at(row, 0)?).ok()?;
                let raw = u32_at(row, 4)?;
                let offset = if vers == 0 {
                    i64::from(raw)
                } else {
                    i64::from(raw as i32)
                };
                reorder = reorder.max(offset.abs());
                for frame in presentation.get_mut(consumed..end)? {
                    *frame = frame.checked_add(offset)?;
                }
                consumed = end;
            }
            if consumed != count {
                return None;
            }
        }
        let mut sync = Vec::new();
        if table.iter().any(|b| b.kind == *b"stss") {
            let stss = child(&table, b"stss")?;
            if version(stss)? != 0 {
                return None;
            }
            for row in rows::<4>(stss)? {
                let at = usize::try_from(u32_at(row, 0)?).ok()?.checked_sub(1)?;
                let pts = presentation.get(at)?.checked_sub(start)?;
                if pts >= 0 {
                    sync.push(pts);
                }
            }
            sync.sort_unstable();
        }
        presentation.retain(|p| *p >= start);
        for p in &mut presentation {
            *p = p.checked_sub(start)?;
        }
        if cancelled() {
            return None;
        }
        presentation.sort_unstable();
        // Validated time origin and a strictly monotonic presentation timeline.
        // Reordered B-pictures are supported; repeated or ambiguous PTS are not.
        if presentation.len() < 2
            || presentation[0] != 0
            || presentation.windows(2).any(|w| w[0] >= w[1])
        {
            return None;
        }
        Some(Self {
            presentation,
            scale: f64::from(scale),
            sync,
            reorder,
        })
    }
    pub fn preroll(&self, pts: f64) -> f64 {
        // A sync sample can have an earlier *decode* time than the requested
        // visible frame. Only warn the demuxer back near that GOP transition.
        // This avoids skipping still-needed open-GOP B-pictures.
        let ticks = pts * self.scale;
        let next = self.sync.partition_point(|p| *p as f64 <= ticks + 0.000_01);
        let threshold = self.reorder as f64 + self.scale * 0.009;
        if self.reorder > 0
            && self
                .sync
                .get(next)
                .is_some_and(|p| (*p as f64 - ticks) <= threshold)
        {
            (threshold / self.scale).clamp(0.012, 1.0)
        } else {
            0.
        }
    }
    pub fn at(&self, time: f64) -> Option<f64> {
        let position = time * self.scale;
        if !position.is_finite() || position < 0. {
            return None;
        }
        let index = self
            .presentation
            .partition_point(|p| (*p as f64) <= position + 0.000_01);
        let i = index.checked_sub(1)?;
        let pts = *self.presentation.get(i)?;
        // A final-frame seek may be in an audio tail. Let the general path
        // handle that, and dense pictures within mpv's 5 ms exact-seek slop.
        if index == self.presentation.len()
            || (i > 0 && (pts - self.presentation[i - 1]) as f64 <= self.scale * 0.0052)
        {
            return None;
        }
        Some(pts as f64 / self.scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wrap(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        [
            (u32::try_from(data.len() + 8).unwrap())
                .to_be_bytes()
                .as_slice(),
            kind,
            data,
        ]
        .concat()
    }
    fn stts(parts: &[(u32, u32)]) -> Vec<u8> {
        [
            0u32.to_be_bytes().to_vec(),
            (parts.len() as u32).to_be_bytes().to_vec(),
            parts
                .iter()
                .flat_map(|(n, s)| [n.to_be_bytes(), s.to_be_bytes()].into_iter().flatten())
                .collect(),
        ]
        .concat()
    }
    #[test]
    fn index_uses_vfr_presentation_order_and_applies_edit() {
        let mut mdhd = vec![0; 24];
        mdhd[12..16].copy_from_slice(&1_000u32.to_be_bytes());
        let mut hdlr = vec![0; 16];
        hdlr[8..12].copy_from_slice(b"vide");
        let mut edits = vec![0; 20];
        edits[7] = 1;
        edits[12..16].copy_from_slice(&40_i32.to_be_bytes());
        edits[17] = 1;
        let table = [
            wrap(b"stts", &stts(&[(1, 40), (1, 70), (2, 40)])),
            wrap(b"ctts", &stts(&[(1, 40), (1, 120), (1, 0), (1, 80)])),
        ]
        .concat();
        let mdia = [
            wrap(b"mdhd", &mdhd),
            wrap(b"hdlr", &hdlr),
            wrap(b"minf", &wrap(b"stbl", &table)),
        ]
        .concat();
        let track = wrap(
            b"trak",
            &[wrap(b"edts", &wrap(b"elst", &edits)), wrap(b"mdia", &mdia)].concat(),
        );
        assert!(Index::from_moov_cancellable(&track, &|| true).is_none());
        let index = Index::from_moov(&track).unwrap();
        assert_eq!(index.presentation, [0, 70, 120, 190]);
        assert_eq!(index.at(0.119), Some(0.070));
        assert_eq!(index.at(0.120), Some(0.120));
        assert_eq!(index.at(0.170), Some(0.120));
        assert_eq!(index.at(0.191), None);
        assert!(Index::from_moov(&[track.clone(), track.clone()].concat()).is_none());
        assert!(Index::from_moov(&[wrap(b"mvex", &[]), track].concat()).is_none());
    }
    #[test]
    fn refuses_dense_or_malformed_rows() {
        let x = Index {
            presentation: vec![0, 4, 11, 30],
            scale: 1_000.,
            sync: vec![0, 30],
            reorder: 9,
        };
        assert_eq!(x.at(0.006), None);
        assert_eq!(x.at(0.012), Some(0.011));
        assert_eq!(x.preroll(0.004), 0.);
        assert!(x.preroll(0.018) > 0.01);
        assert!(rows::<8>(&[0; 9]).is_none());
        assert!(children(b"\x00\x00\x00\x01moov\xff\xff\xff\xff\xff\xff\xff\xff").is_none());
        assert!(children(b"\x00\x00\x00\x03trak").is_none());
    }
}
