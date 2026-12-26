//! Library and review state stay independent of window handles or a decoder.

use crate::core::{Note, stamp, title};
use crate::engine::{Info, State};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Consume one settled end of actual playback. mpv's decoder can report
/// EOF before the output device has drained or the last clock update arrives.
#[derive(Default)]
pub struct QueueFinish {
    armed: bool,
}
impl QueueFinish {
    pub fn clear(&mut self) {
        self.armed = false;
    }
    pub fn observe(&mut self, eof: bool, paused: bool, seeking: bool) -> bool {
        if seeking {
            return false;
        }
        if !eof {
            self.armed = !paused;
            return false;
        }
        // keep-open-pause is enabled, so the pause is the decoder’s signal
        // that it is holding at the actual end, not just that EOF was read.
        paused && std::mem::take(&mut self.armed)
    }
}

#[cfg(test)]
#[test]
fn queue_finish_waits_until_output_drains_and_consumes_once() {
    let mut finish = QueueFinish::default();
    assert!(!finish.observe(false, false, false));
    assert!(!finish.observe(true, false, false));
    assert!(!finish.observe(true, true, true));
    assert!(finish.observe(true, true, false));
    assert!(!finish.observe(true, true, false));
    // Stepping or seeking on a deliberately paused file is not playback.
    assert!(!finish.observe(false, true, false));
    assert!(!finish.observe(true, true, false));
    assert!(!finish.observe(false, false, false));
    finish.clear();
    assert!(!finish.observe(true, true, false));
}

struct Shuffle {
    order: Vec<usize>,
    cursor: usize,
    round: usize,
    rng: u64,
}

impl Shuffle {
    fn new(len: usize, anchor: usize, seed: u64) -> Self {
        let mut order = (0..len).collect::<Vec<_>>();
        order.swap(0, anchor);
        let mut rng = seed | 1;
        permute(&mut order[1..], &mut rng);
        Self {
            order,
            cursor: 0,
            round: 0,
            rng,
        }
    }
}

// This RNG is for playback order only, never for anything security-related.
fn permute(items: &mut [usize], state: &mut u64) {
    for i in (1..items.len()).rev() {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        items.swap(i, (*state % (i as u64 + 1)) as usize);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueueStep {
    pub index: usize,
    pub wrapped: bool,
    pub direction: isize,
}

#[derive(Default)]
pub struct Queue {
    pub files: Vec<PathBuf>,
    pub filtered: Vec<usize>,
    pub current: Option<usize>,
    keys: Vec<String>,
    pub query: String,
    shuffle: Option<Shuffle>,
}
impl Queue {
    pub fn reset(&mut self, files: Vec<PathBuf>) {
        *self = Self::default();
        self.add(files);
    }
    pub fn add(&mut self, files: Vec<PathBuf>) {
        self.add_scanned(crate::core::ScannedFiles {
            files,
            ..Default::default()
        });
    }
    pub fn add_scanned(&mut self, scan: crate::core::ScannedFiles) {
        let old_len = self.files.len();
        let mut known: std::collections::HashSet<_> = self.files.iter().cloned().collect();
        for (row, f) in scan.files.into_iter().enumerate() {
            // Record list entries too so a folder added afterwards cannot
            // append them again. Only another authored row may repeat them.
            if known.insert(f.clone()) || scan.listed.contains(&row) {
                self.keys.push(title(&f).to_lowercase());
                self.files.push(f);
            }
        }
        if let Some(shuffle) = &mut self.shuffle
            && self.files.len() > old_len
        {
            shuffle.order.extend(old_len..self.files.len());
            permute(&mut shuffle.order[shuffle.cursor + 1..], &mut shuffle.rng);
            // The newly expanded round has a different boundary.
            shuffle.round = 0;
        }
        self.filter(self.query.clone());
    }
    pub fn filter(&mut self, q: String) {
        let key = q.trim().to_lowercase();
        self.query = q;
        self.filtered = self
            .keys
            .iter()
            .enumerate()
            .filter_map(|(i, name)| name.contains(&key).then_some(i))
            .collect();
    }
    pub fn shuffled(&self) -> bool {
        self.shuffle.is_some()
    }
    pub fn toggle_shuffle(&mut self, seed: u64) {
        if self.shuffled() {
            self.shuffle = None;
        } else if self.files.len() > 1 {
            self.shuffle = Some(Shuffle::new(
                self.files.len(),
                self.current.unwrap_or(0),
                seed,
            ));
        }
    }
    pub fn step(&self, direction: isize, wrap: bool) -> Option<QueueStep> {
        let i = self.current.filter(|i| *i < self.files.len())?;
        let len = self.files.len();
        if len < 2 || !matches!(direction, -1 | 1) {
            return None;
        }
        let (cursor, order, can_wrap) = if let Some(shuffle) = &self.shuffle {
            debug_assert_eq!(shuffle.order[shuffle.cursor], i);
            (
                shuffle.cursor,
                Some(&shuffle.order),
                wrap && (direction > 0 || shuffle.round > 0),
            )
        } else {
            (i, None, wrap)
        };
        let (next, wrapped) =
            if let Some(next) = cursor.checked_add_signed(direction).filter(|v| *v < len) {
                (next, false)
            } else if can_wrap {
                (if direction < 0 { len - 1 } else { 0 }, true)
            } else {
                return None;
            };
        Some(QueueStep {
            index: order.map_or(next, |list| list[next]),
            wrapped,
            direction,
        })
    }
    pub fn adjacent(&self, direction: isize, wrap: bool) -> Option<usize> {
        self.step(direction, wrap).map(|step| step.index)
    }
    pub fn select(&mut self, i: usize, step: Option<QueueStep>) {
        if i >= self.files.len() {
            return;
        }
        if let Some(shuffle) = &mut self.shuffle {
            if let Some(step) = step {
                if step.wrapped {
                    if step.direction > 0 {
                        shuffle.round = shuffle.round.saturating_add(1);
                        shuffle.cursor = 0;
                    } else {
                        shuffle.round = shuffle.round.saturating_sub(1);
                        shuffle.cursor = self.files.len() - 1;
                    }
                } else {
                    shuffle.cursor = shuffle.cursor.saturating_add_signed(step.direction);
                }
                debug_assert_eq!(shuffle.order[shuffle.cursor], i);
            } else if self.current != Some(i) {
                // Explicitly jumping to a row starts a new pass from that file.
                *shuffle = Shuffle::new(self.files.len(), i, shuffle.rng.wrapping_add(2));
            }
        }
        self.current = Some(i);
    }
    pub fn selected(&self, row: isize) -> Option<usize> {
        self.filtered.get(usize::try_from(row).ok()?).copied()
    }
    /// Filtering can hide the current item. Only playback may fall back
    /// to the first match. Removing and moving always need a selection.
    pub fn play_target(&self, row: isize) -> Option<usize> {
        if row == -1 {
            self.filtered.first().copied()
        } else {
            self.selected(row)
        }
    }
    pub fn row(&self, index: usize) -> Option<usize> {
        self.filtered.iter().position(|v| *v == index)
    }
    pub fn playing(&self) -> Option<&Path> {
        self.current
            .and_then(|i| self.files.get(i))
            .map(PathBuf::as_path)
    }
    /// A comparison using the playing file should stay on its occurrence,
    /// even if the same path also appears earlier in a playlist.
    pub fn ensure_file(&mut self, path: PathBuf) -> usize {
        if let Some(i) = self.current.filter(|&i| self.files.get(i) == Some(&path)) {
            return i;
        }
        if let Some(i) = self.files.iter().position(|file| file == &path) {
            return i;
        }
        let i = self.files.len();
        self.add(vec![path]);
        i
    }
    pub fn slide(&mut self, i: usize, delta: isize) -> Option<usize> {
        let j = i.checked_add_signed(delta)?;
        if j >= self.files.len() || i >= self.files.len() || !self.query.trim().is_empty() {
            return None;
        }
        self.files.swap(i, j);
        self.keys.swap(i, j);
        if let Some(shuffle) = &mut self.shuffle {
            for row in &mut shuffle.order {
                if *row == i {
                    *row = j;
                } else if *row == j {
                    *row = i;
                }
            }
        }
        if self.current == Some(i) {
            self.current = Some(j);
        } else if self.current == Some(j) {
            self.current = Some(i);
        }
        Some(j)
    }
    /// Nothing from the queue is playing (a stream took over).
    pub fn clear_current(&mut self) {
        self.current = None;
        // There's no active position to anchor a shuffled pass anymore.
        self.shuffle = None;
    }
    pub fn remove_failed(&mut self, i: usize) -> bool {
        if self.current != Some(i) || i >= self.files.len() {
            return false;
        }
        self.current = None;
        // There's no active position to anchor a shuffled pass anymore.
        self.shuffle = None;
        self.remove(i)
    }
    pub fn remove(&mut self, i: usize) -> bool {
        if Some(i) == self.current || i >= self.files.len() {
            return false;
        }
        self.files.remove(i);
        self.keys.remove(i);
        if self.files.len() < 2 {
            self.shuffle = None;
        } else if let Some(shuffle) = &mut self.shuffle {
            let removed = shuffle
                .order
                .iter()
                .position(|&v| v == i)
                .expect("shuffle index");
            shuffle.order.remove(removed);
            if removed < shuffle.cursor {
                shuffle.cursor -= 1;
            }
            for row in &mut shuffle.order {
                if *row > i {
                    *row -= 1;
                }
            }
        }
        self.current = self.current.map(|v| if v > i { v - 1 } else { v });
        self.filter(self.query.clone());
        true
    }
}
#[cfg(test)]
#[test]
fn shuffle_visits_each_item_once_and_keeps_history_on_back() {
    let mut q = Queue::default();
    q.reset((0..8).map(|n| PathBuf::from(format!("{n}.mov"))).collect());
    q.select(3, None);
    q.toggle_shuffle(4949);
    assert_eq!(q.step(-1, true), None);
    let mut seen = std::collections::HashSet::from([3]);
    let forward = q.step(1, false).unwrap();
    q.select(forward.index, Some(forward));
    let back = q.step(-1, false).unwrap();
    assert_eq!(back.index, 3);
    q.select(back.index, Some(back));
    assert_eq!(q.step(1, false), Some(forward));
    while let Some(step) = q.step(1, false) {
        assert!(seen.insert(step.index));
        q.select(step.index, Some(step));
    }
    assert_eq!(seen.len(), 8);
    let prior = q.current;
    let wrap = q.step(1, true).unwrap();
    assert_eq!(wrap.index, 3);
    assert!(wrap.wrapped);
    q.select(wrap.index, Some(wrap));
    let reverse_wrap = q.step(-1, true).unwrap();
    assert!(reverse_wrap.wrapped);
    assert_eq!(Some(reverse_wrap.index), prior);
    q.toggle_shuffle(0);
    assert_eq!(q.adjacent(1, false), Some(4));
}

#[cfg(test)]
#[test]
fn shuffle_keeps_playing_identity_during_filter_edit_and_append() {
    let mut q = Queue::default();
    q.reset(["A", "B", "C", "D"].map(PathBuf::from).to_vec());
    q.select(0, None);
    q.toggle_shuffle(63);
    let next = q.step(1, false).unwrap();
    let next_file = q.files[next.index].clone();
    assert_eq!(q.slide(0, 1), Some(1));
    assert_eq!(q.playing(), Some(Path::new("A")));
    assert_eq!(q.files[q.step(1, false).unwrap().index], next_file);
    q.filter("hidden".into());
    assert!(q.filtered.is_empty());
    let removed = q.files.iter().position(|p| p == &next_file).unwrap();
    assert!(q.remove(removed));
    q.add(vec![PathBuf::from("E")]);
    let mut names = std::collections::HashSet::new();
    while let Some(step) = q.step(1, false) {
        assert!(names.insert(q.files[step.index].clone()));
        q.select(step.index, Some(step));
    }
    assert!(!names.contains(&next_file));
    assert!(names.contains(Path::new("E")));
    q.select(0, None);
    assert_eq!(q.step(-1, true), None);
}

#[cfg(test)]
#[test]
fn queue_navigation_wraps_only_if_explicitly_enabled() {
    let mut q = Queue::default();
    q.reset(vec![PathBuf::from("A.mov")]);
    assert_eq!(q.adjacent(1, true), None);
    q.current = Some(0);
    assert_eq!(q.adjacent(-1, true), None);
    q.add(vec![PathBuf::from("B.mov")]);
    q.filter("only a".into());
    assert_eq!(q.adjacent(-1, false), None);
    assert_eq!(q.adjacent(-1, true), Some(1));
    q.current = Some(1);
    assert_eq!(q.adjacent(1, false), None);
    assert_eq!(q.adjacent(1, true), Some(0));
}

#[cfg(test)]
#[test]
fn exit_export_disambiguates_namesakes_and_keeps_drafts_separate() {
    let mut journal = Journal::default();
    let a = PathBuf::from("A/final.mov");
    let b = PathBuf::from("B/final.mov");
    assert!(journal.add(a.clone(), 12., "first note"));
    journal.edit_draft(&a, 8., "first draft".into());
    journal.edit_draft(&b, 3., "second draft".into());
    let out = journal.recovery_packet(Some(&b), "second draft");
    assert_eq!(out["items"][0]["item"], 1);
    assert_eq!(out["drafts"][0]["item"], 1);
    assert_eq!(out["drafts"][1]["item"], 2);
    assert_eq!(out["drafts"][1]["text"], "second draft");
    assert_eq!(out["drafts"][0]["at_ms"], 8000);
    assert_eq!(out["drafts"][1]["time"], "00:03.000");
    assert!(!out.to_string().contains("A/final.mov"));
}

#[derive(Default)]
pub struct Journal {
    pub notes: HashMap<PathBuf, Vec<Note>>,
    drafts: HashMap<PathBuf, Note>,
}
impl Journal {
    pub fn draft(&self, path: Option<&Path>) -> Option<&Note> {
        self.drafts.get(path?)
    }

    /// Pin a draft to the frame where typing began, even across seeks and
    /// queue switches. Clearing the field allows a new timestamp.
    pub fn edit_draft(&mut self, path: &Path, at: f64, text: String) {
        if text.trim().is_empty() {
            self.drafts.remove(path);
        } else if let Some(draft) = self.drafts.get_mut(path) {
            draft.text = text;
        } else if at.is_finite() && at >= 0. {
            self.drafts.insert(path.to_owned(), Note { at, text });
        }
    }

    pub fn submit_draft(&mut self, path: &Path) -> bool {
        let Some(draft) = self.drafts.get(path).cloned() else {
            return false;
        };
        if !self.add(path.to_owned(), draft.at, &draft.text) {
            return false;
        }
        self.drafts.remove(path);
        true
    }

    pub fn pending_counts(
        &self,
        unsaved: &std::collections::HashSet<PathBuf>,
        active: Option<&Path>,
        draft: &str,
    ) -> (usize, usize) {
        let notes = unsaved.iter().map(|p| self.get(Some(p)).len()).sum();
        (notes, self.pending_drafts(active, draft).len())
    }

    fn pending_drafts<'a>(
        &'a self,
        active: Option<&'a Path>,
        draft: &'a str,
    ) -> Vec<(&'a Path, &'a str)> {
        let mut drafts: Vec<_> = self
            .drafts
            .iter()
            .filter(|(path, _)| Some(path.as_path()) != active)
            .map(|(path, draft)| (path.as_path(), draft.text.as_str()))
            .collect();
        if let Some(path) = active
            && !draft.trim().is_empty()
        {
            drafts.push((path, draft));
        }
        drafts.sort_unstable_by_key(|(path, _)| *path);
        drafts
    }

    pub fn recovery_packet(&self, active: Option<&Path>, current_draft: &str) -> Value {
        let mut packet = self.packet();
        let drafts = self.pending_drafts(active, current_draft);
        let mut note_paths: Vec<&Path> = self
            .notes
            .iter()
            .filter(|(_, notes)| !notes.is_empty())
            .map(|(p, _)| p.as_path())
            .collect();
        note_paths.sort_unstable();
        let mut all_paths = note_paths.clone();
        all_paths.extend(drafts.iter().map(|(p, _)| *p));
        all_paths.sort_unstable();
        all_paths.dedup();
        let id = |path: &Path| all_paths.binary_search(&path).expect("review item exists") + 1;
        if let Some(items) = packet["items"].as_array_mut() {
            for (item, path) in items.iter_mut().zip(note_paths) {
                item["item"] = json!(id(path));
            }
        }
        packet["drafts"] = Value::Array(
            drafts
                .into_iter()
                .map(|(path, text)| {
                    let mut row =
                        json!({"item":id(path),"file":title(path),"text":text,"submitted":false});
                    if let Some(draft) = self.draft(Some(path)) {
                        row["at_ms"] = json!((draft.at * 1000.).round() as u64);
                        row["time"] = json!(stamp(draft.at, true));
                    }
                    row
                })
                .collect(),
        );
        packet
    }

    /// An explicitly requested report of submitted notes. Omit parent paths,
    /// draft text, empty entries and unrelated history. Keep namesakes distinct.
    pub fn packet(&self) -> Value {
        let mut files: Vec<_> = self.notes.iter().filter(|(_, n)| !n.is_empty()).collect();
        files.sort_by_key(|(f, _)| *f);
        let items:Vec<_>= files.into_iter().enumerate().map(|(index,(f,n))| {
            let notes:Vec<_>= n.iter().map(|note|json!({"at_ms":(note.at*1000.).round() as u64,"time":stamp(note.at,true),"text":note.text})).collect();
            json!({"item":index+1,"file": title(f),"notes":notes})
        }).collect();
        json!({"schema":"fio.review.v1","items":items})
    }
    pub fn get(&self, path: Option<&Path>) -> &[Note] {
        path.and_then(|f| self.notes.get(f))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    pub fn add(&mut self, path: PathBuf, at: f64, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() || !at.is_finite() || at < 0. {
            return false;
        }
        let notes = self.notes.entry(path).or_default();
        let at = (at * 1000.).round() / 1000.;
        if notes.iter().any(|n| n.text == text && n.at == at) {
            return false;
        }
        let idx = notes.partition_point(|n| n.at <= at);
        notes.insert(
            idx,
            Note {
                at,
                text: text.to_owned(),
            },
        );
        true
    }
}
/// Use application-local, explicit exports only. Never infer a path from media tags.
pub fn savedir() -> io::Result<PathBuf> {
    let dir = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("No profile directory"))?
        .join("Fio Exports");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}
pub fn unique(prefix: &str, ext: &str) -> io::Result<PathBuf> {
    let dir = savedir()?;
    let tick = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros();
    let dest = dir.join(format!("{prefix}-{tick}-{}.{ext}", std::process::id()));
    if dest.try_exists()? {
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Export already exists",
        ))
    } else {
        Ok(dest)
    }
}
pub fn save(prefix: &str, ext: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    let file = unique(prefix, ext)?;
    let mut out = fs::File::create_new(&file)?;
    if let Err(e) = out.write_all(bytes).and_then(|()| out.sync_all()) {
        // Never leave a truncated export that looks complete.
        drop(out);
        let _ = fs::remove_file(&file);
        return Err(e);
    }
    Ok(file)
}
pub fn diagnostics(i: &Info, s: &State, hardware: bool) -> Value {
    // Only these fields can be exported: intentionally no filenames, captions,
    // titles, device names, language/track metadata or recently opened items.
    json!({"schema":"fio.diagnostics.v1","app":env!("FIO_BUILD_VERSION"),
        "media":{"dimensions":[i.width,i.height],"nominal_fps":i.fps,"video":i.video,"audio":i.audio,
            "primaries":i.primaries,"transfer":i.transfer,"demux":i.source_demux,
            "audio_tracks":i.audio_tracks.len(),"subtitle_tracks":i.subs.len(),"chapters":i.chapters.len(),
            "still_image":i.still, "album_art":i.cover, "audio_hz":i.audio_hz,"audio_channels":i.audio_channels,
            "audio_layout":i.audio_layout,
            "audio_delay":s.audio_delay,"rotation":s.rotation,"deinterlace":s.deinterlace,
            "audio_id":i.audio_tracks.iter().find(|t|t.selected).map(|t|t.id),
            "subtitle_id":i.subs.iter().find(|t|t.selected).map(|t|t.id),
            "secondary_id":i.subs.iter().find(|t|t.secondary).map(|t|t.id),
            "subtitle_delay":s.delay,"secondary_delay":s.secondary_delay},
        "engine":{"mpv":i.mpv,"ffmpeg":i.ffmpeg,"video_output":i.vo,"reported_target":i.output_trc,"reported_target_basis":"renderer-reported transfer, not measured display output",
            "automatic_hwdec":hardware,"decoder":i.hw,"pixel_format":i.pixfmt,"audio_output":i.audio_out,
            "audio_output_format":i.output_audio},
        "playback":{"drops":s.dropped,"avsync_seconds":s.avsync,"speed":s.speed,"volume_percent":s.volume,"muted":s.muted,
            "position_seconds":s.position,"duration_seconds":s.duration,"paused":s.paused,
            "network_timing":s.network,
            "indexed_seeks":s.indexed_seeks,"index_fallbacks":s.index_fallbacks}})
}
pub fn doctor(i: &Info, s: &State, hardware: bool) -> Vec<(String, String)> {
    let decoder = if i.hw.is_empty() || i.hw == "no" {
        if hardware {
            "Software (auto)"
        } else {
            "Software (forced)"
        }
    } else {
        &i.hw
    };
    let present = |x: &str| {
        if x.is_empty() {
            "Not reported".to_owned()
        } else {
            x.to_owned()
        }
    };
    let output = if i.vo == "libmpv" {
        "SDR · experimental".to_owned()
    } else {
        present(&i.output_trc)
    };
    vec![
        (
            "Picture".into(),
            if i.width > 0 {
                format!("{} × {}", i.width, i.height)
            } else {
                "Audio only".to_owned()
            },
        ),
        ("Nominal fps".into(), format!("{:.3}", i.fps)),
        ("Video".into(), present(&i.video)),
        ("Decoder".into(), decoder.into()),
        ("Pixel format".into(), present(&i.pixfmt)),
        ("Input".into(), format!("{}  {}", i.primaries, i.transfer)),
        ("Renderer target".into(), output),
        ("Video output".into(), present(&i.vo)),
        ("Audio".into(), format!("{}  {}", i.audio, i.audio_out)),
        (
            "A/V sync".into(),
            s.avsync
                .map(|x| format!("{:+.1} ms", x * 1000.))
                .unwrap_or_else(|| "Not reported".into()),
        ),
        ("Frame drops".into(), s.dropped.to_string()),
        ("Demuxer".into(), present(&i.source_demux)),
        ("Player".into(), present(&i.mpv)),
        ("FFmpeg".into(), present(&i.ffmpeg)),
        ("Position".into(), stamp(s.position, true)),
    ]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn playlist_repeats_survive_navigation_edits_append_and_export() {
        let dir = std::env::temp_dir().join(format!("fio-repeat-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let a = dir.join("a.mp4");
        let b = dir.join("b.mp4");
        let list = dir.join("list.pls");
        let saved = dir.join("saved.fioqueue");
        let m3u = dir.join("repeat.m3u8");
        fs::write(&a, b"fixture").unwrap();
        fs::write(&b, b"fixture").unwrap();
        fs::write(
            &list,
            b"[playlist]\nFile1=a.mp4\nFile2=b.mp4\nFile3=a.mp4\n",
        )
        .unwrap();
        let scan = |inputs| {
            let (rows, bad, _) = crate::core::scan(inputs, &Default::default());
            assert_eq!(bad, 0);
            rows
        };
        let mut q = Queue::default();
        q.add_scanned(scan(vec![list.clone()]));
        assert_eq!(q.files, [a.clone(), b.clone(), a.clone()]);
        fs::write(&saved, crate::media::encode_queue(&q.files).unwrap()).unwrap();
        fs::write(&m3u, crate::media::encode_playlist(&q.files).unwrap()).unwrap();
        for path in [&saved, &m3u] {
            let mut reopened = Queue::default();
            reopened.add_scanned(scan(vec![path.clone()]));
            assert_eq!(reopened.files, q.files);
        }
        q.select(1, None);
        assert_eq!(q.adjacent(-1, false), Some(0));
        assert_eq!(q.adjacent(1, false), Some(2));
        q.filter("a.mp4".into());
        let last = q.selected(1).unwrap();
        assert_eq!(last, 2);
        q.select(last, None);
        assert_eq!(q.ensure_file(a.clone()), last);
        q.filter(String::new());
        q.toggle_shuffle(42);
        assert_eq!(q.slide(last, -1), Some(1));
        assert_eq!(q.current, Some(1));
        let next = q.step(1, false).unwrap();
        q.select(next.index, Some(next));
        assert_eq!(q.adjacent(-1, false), Some(1));
        assert_eq!(q.adjacent(1, false), Some(2 - next.index));
        // Ordinary files and folders still deduplicate. List rows do not.
        q.add_scanned(scan(vec![dir.clone(), list.clone(), a.clone()]));
        assert_eq!(q.files.len(), 6);
        assert_eq!(&q.files[3..], [a.clone(), b.clone(), a.clone()]);
        for path in [list, saved, m3u, a, b] {
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn doctor_separates_sdr_source_from_reported_pq_target() {
        let info = Info {
            primaries: "bt.709".into(),
            transfer: "bt.1886".into(),
            output_trc: "pq".into(),
            vo: "gpu-next".into(),
            ..Info::default()
        };
        let rows = doctor(&info, &State::default(), true);
        assert!(rows.contains(&("Input".into(), "bt.709  bt.1886".into())));
        assert!(rows.contains(&("Renderer target".into(), "pq".into())));
    }
    #[test]
    fn discard_failed_current_keeps_remaining_order_and_does_not_select_a_file() {
        let mut q = queue();
        q.toggle_shuffle(1);
        assert!(!q.remove(1));
        assert!(q.remove_failed(1));
        assert_eq!(q.files, [PathBuf::from("a.mov"), PathBuf::from("c.mov")]);
        assert_eq!(q.current, None);
        assert!(!q.shuffled());
    }
    fn queue() -> Queue {
        let mut q = Queue::default();
        q.reset(
            ["a.mov", "b.mov", "c.mov", "a.mov"]
                .into_iter()
                .map(PathBuf::from)
                .collect(),
        );
        q.current = Some(1);
        q
    }
    #[test]
    fn export_includes_submitted_notes_without_parent_paths() {
        let mut j = Journal::default();
        for folder in ["hidden-a", "hidden-b"] {
            let f = PathBuf::from(folder).join("shot.mov");
            j.edit_draft(&f, 1., "secret".into());
            assert!(j.add(f, 0.085, "Keep this shot"));
        }
        let p = j.packet();
        let s = p.to_string();
        assert_eq!(p["items"][1]["notes"][0]["at_ms"], 85);
        assert_eq!(p["items"][1]["file"], "shot.mov");
        assert!(!s.contains("secret") && !s.contains("hidden"));
    }
    #[test]
    fn virtual_queue() {
        let mut q = Queue::default();
        q.add(
            (0..10_000)
                .map(|i| PathBuf::from(format!("clip-{i:05}.MP4")))
                .collect(),
        );
        q.filter("0099".into());
        assert_eq!(q.filtered.len(), 11);
        assert_eq!(q.selected(-1), None);
        assert_eq!(q.selected(0), Some(99));
        assert_eq!(q.selected(11), None);
    }
    #[test]
    fn reorder_retains_file() {
        let mut q = queue();
        assert_eq!(q.files.len(), 3);
        assert_eq!(q.slide(2, -1), Some(1));
        assert_eq!(q.current, Some(2));
        q.remove(0);
        assert_eq!(q.playing(), Some(Path::new("b.mov")));
        assert!(!q.remove(1));
    }
    #[test]
    fn playing_the_first_match_does_not_select_it_for_removal() {
        let mut q = queue();
        assert_eq!(q.playing(), Some(Path::new("b.mov")));
        assert_eq!(q.play_target(2), Some(2));
        q.filter("C.MO".into());
        assert_eq!(q.play_target(-1), Some(2));
        assert_eq!(q.play_target(1), None);
        assert_eq!(q.selected(-1), None);
        assert_eq!(q.playing(), Some(Path::new("b.mov")));
        q.filter("missing".into());
        assert_eq!(q.play_target(-1), None);
        assert_eq!(q.playing(), Some(Path::new("b.mov")));
    }
    #[test]
    fn filtered_removal() {
        let mut q = queue();
        q.filter("C.MO".into());
        assert_eq!(q.selected(0), Some(2));
        assert_eq!(q.slide(2, -1), None);
        q.remove(2);
        assert_eq!(q.selected(0), None);
        assert_eq!(q.playing(), Some(Path::new("b.mov")));
    }
    #[test]
    fn privacy() {
        let i = Info {
            chapters: vec![(0., "secret".into())],
            ..Default::default()
        };
        assert!(
            !diagnostics(&i, &State::default(), true)
                .to_string()
                .contains("secret")
        );
    }
    #[test]
    fn note_drafts_keep_the_first_frame_until_cleared_or_submitted() {
        let mut j = Journal::default();
        let a = Path::new("first.mov");
        let b = Path::new("second.mov");
        j.edit_draft(a, 1.234, "one".into());
        j.edit_draft(b, 3., "two".into());
        j.edit_draft(a, 4., "one edited".into());
        assert!(j.submit_draft(a));
        assert_eq!(j.get(Some(a))[0].at, 1.234);
        assert_eq!(j.get(Some(a))[0].text, "one edited");
        assert!(j.draft(Some(a)).is_none());
        assert_eq!(j.draft(Some(b)).unwrap().at, 3.);
        j.edit_draft(a, 1.234, " one edited ".into());
        assert!(!j.submit_draft(a));
        assert!(j.draft(Some(a)).is_some());
        j.edit_draft(a, 5., " ".into());
        j.edit_draft(a, 6., "one edited".into());
        assert!(j.submit_draft(a));
        assert_eq!(j.get(Some(a))[1].at, 6.);
    }
    #[test]
    fn notes_per_file() {
        let mut n = Journal::default();
        let p = Path::new("one");
        assert!(n.add(p.into(), 2., "A"));
        assert!(n.add(p.into(), 1., "B"));
        assert!(!n.add(p.into(), 1., " B "));
        assert_eq!(n.get(Some(p))[0].text, "B");
        assert!(n.get(Some(Path::new("other"))).is_empty());
    }
}
