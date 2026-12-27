use super::*;
use crate::subtitle_cues::{TrackRef, pick_source, search};
use std::fs;

fn track(number: u64, codec: Codec) -> Embedded {
    Embedded {
        id: 1,
        number,
        codec,
        origin_us: 0,
    }
}

fn load(data: &[u8], track: Embedded) -> Result<Vec<Cue>, &'static str> {
    let path = std::env::temp_dir().join(format!(
        "fio-timed-text-{}-{}",
        std::process::id(),
        track.number
    ));
    fs::write(&path, data).unwrap();
    let result = read(&path, track, &AtomicBool::new(false));
    fs::remove_file(path).unwrap();
    result
}

fn element(id: &[u8], body: &[u8]) -> Vec<u8> {
    assert!(body.len() < 127);
    [id, &[0x80 | body.len() as u8], body].concat()
}

#[test]
fn matroska_track_number_signed_time_and_ass_escapes() {
    let join = |id: &[u8], parts: &[Vec<u8>]| element(id, &parts.concat());
    let entry = join(
        &[0xae],
        &[
            element(&[0xd7], &[7]),
            element(&[0x83], &[17]),
            element(&[0x86], b"S_TEXT/ASS"),
        ],
    );
    let group = join(
        &[0xa0],
        &[
            element(
                &[0xa1],
                b"\x87\xff\x9c\x000,0,Default,,0,0,0,,{\\i1}Hola,{\\p1}m 0 0{\\p0}\\Nmundo\xff",
            ),
            element(&[0x9b], &[0x03, 0xe8]),
        ],
    );
    let cluster = join(
        &[0x1f, 0x43, 0xb6, 0x75],
        &[
            element(&[0xe7], &[0x07, 0xd0]),
            element(&[0xa3], b"\x82\x00\x00\x00Other"),
            group,
        ],
    );
    let data = [
        element(&[0x1a, 0x45, 0xdf, 0xa3], &[]),
        vec![0x18, 0x53, 0x80, 0x67, 0xff],
        element(&[0x16, 0x54, 0xae, 0x6b], &entry),
        cluster,
    ]
    .concat();
    let mut ass = track(7, Codec::Ass);
    ass.origin_us = 100_000;
    let lines = load(&data, ass).unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text, "Hola, mundo\u{fffd}");
    assert!((lines[0].start - 1.8).abs() < 1e-9);
    assert!((lines[0].end - 2.8).abs() < 1e-9);
    assert!(load(&data, track(8, Codec::Ass)).is_err());
    assert!(load(&data[..data.len() - 1], ass).is_err());
}

fn atom(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
    [&((data.len() + 8) as u32).to_be_bytes()[..], name, data].concat()
}

fn table(name: &[u8; 4], values: &[u32]) -> Vec<u8> {
    atom(
        name,
        &values
            .iter()
            .flat_map(|v| v.to_be_bytes())
            .collect::<Vec<_>>(),
    )
}

#[test]
fn mp4_clear_events_chunk_tables_and_sample_bounds() {
    let make = |offset, kind: &[u8; 4]| {
        let stbl = atom(
            b"stbl",
            &[
                table(b"stsd", &[0, 1, 8, u32::from_be_bytes(*kind)]),
                table(b"stts", &[0, 2, 1, 500, 1, 1500]),
                table(b"stsz", &[0, 0, 2, 2, 7]),
                table(b"stsc", &[0, 1, 1, 2, 1]),
                table(b"stco", &[0, 1, offset]),
            ]
            .concat(),
        );
        let mdia = atom(
            b"mdia",
            &[table(b"mdhd", &[0, 0, 0, 1000]), atom(b"minf", &stbl)].concat(),
        );
        let trak = atom(b"trak", &[table(b"tkhd", &[0, 0, 0, 3]), mdia].concat());
        [
            atom(b"mdat", b"\0\0\0\x05Caf\xc3\xa9"),
            atom(b"moov", &trak),
        ]
        .concat()
    };
    let tx = track(3, Codec::MovText);
    let lines = load(&make(8, b"tx3g"), tx).unwrap();
    assert_eq!(search(&lines, "cafe"), [0]);
    assert_eq!((lines[0].start, lines[0].end), (0.5, 2.));
    assert_eq!(load(&make(8, b"text"), tx).unwrap().len(), lines.len());
    assert!(load(&make(8, b"c608"), tx).is_err());
    assert!(load(&make(0, b"tx3g"), tx).is_err());
    assert!(load(&make(9, b"tx3g"), tx).is_err());
}

#[test]
fn prefers_selected_local_text_and_labels_fallback_on_failure() {
    let root = std::env::temp_dir().join(format!("fio-embedded-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let sidecar = root.join("voice.srt");
    fs::write(&sidecar, "00:00:01,000 --> 00:00:02,000\nVoice\n").unwrap();
    let tracks = [
        TrackRef {
            selected: true,
            text: true,
            external: None,
            embedded: Some(track(2, Codec::Utf8)),
        },
        TrackRef {
            selected: false,
            text: true,
            external: Some(&sidecar),
            embedded: None,
        },
    ];
    let video = root.join("missing.mkv");
    let source = pick_source(&tracks, Some(&video)).unwrap();
    assert!(source.track.is_some());
    assert!(pick_source(&tracks, None).unwrap().track.is_none());
    let lang = crate::languages::Lang::default();
    assert!(source.load(lang, &AtomicBool::new(true)).is_err());
    let (lines, label) = source.load(lang, &AtomicBool::new(false)).unwrap();
    assert_eq!(lines[0].text, "Voice");
    assert!(label.contains("not the subtitles on screen"));
    fs::remove_file(sidecar).unwrap();
    fs::remove_dir(root).unwrap();
}
