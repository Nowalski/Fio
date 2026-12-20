//! Safe inferences from real embedded chapter tables, shared by desktop shells.

/// Keep navigation useful even when the original order or boundaries are
/// ambiguous. Callers must not infer a skip range from a table repaired here.
pub(crate) fn prepare(chapters: &mut Vec<(f64, String)>, complete: bool) -> bool {
    let mut reliable = complete;
    chapters.retain(|(at, _)| {
        let valid = at.is_finite() && *at >= 0.;
        reliable &= valid;
        valid
    });
    reliable &= chapters.windows(2).all(|pair| pair[0].0 < pair[1].0);
    if !reliable {
        chapters.sort_by(|a, b| a.0.total_cmp(&b.0));
        chapters.dedup_by(|a, b| a.0 == b.0);
    }
    reliable
}

/// The caller supplies whether the *original* decoded table was complete and
/// in strict timeline order. The end is the next real chapter's start; it is
/// never inferred from the end of the file or a repaired duplicate boundary.
pub(crate) fn opening(
    chapters: &[(f64, String)],
    duration: f64,
    reliable: bool,
) -> Option<(f64, f64, &str)> {
    if !reliable || !duration.is_finite() || duration <= 0. {
        return None;
    }
    chapters.windows(2).find_map(|pair| {
        let (start, label) = &pair[0];
        let end = pair[1].0;
        let name = label.trim().to_ascii_lowercase();
        (matches!(
            name.as_str(),
            "intro"
                | "opening"
                | "opening credits"
                | "opening titles"
                | "opening theme"
                | "title sequence"
                | "opening sequence"
                | "op"
                | "vorspann"
        ) && start.is_finite()
            && end.is_finite()
            && *start >= 0.
            && end < (duration * 0.5 + 0.001).min(300.)
            && (2. ..=120.).contains(&(end - start)))
        .then_some((*start, end, label.as_str()))
    })
}

/// A named end-credits chapter in the second half of a reliable table, at
/// most 20 minutes long. The end is the next chapter's start, so a scene
/// after the credits stays reachable; without one, the credits run to the
/// end of the file.
#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn closing(
    chapters: &[(f64, String)],
    duration: f64,
    reliable: bool,
) -> Option<(f64, f64, &str)> {
    if !reliable || !duration.is_finite() || duration <= 0. {
        return None;
    }
    chapters.iter().enumerate().find_map(|(i, (start, label))| {
        let end = chapters.get(i + 1).map_or(duration, |next| next.0);
        let name = label.trim().to_ascii_lowercase();
        (matches!(
            name.as_str(),
            "credits"
                | "end credits"
                | "ending credits"
                | "closing credits"
                | "end titles"
                | "closing titles"
                | "ending"
                | "ending theme"
                | "outro"
                | "ed"
                | "abspann"
        ) && start.is_finite()
            && *start >= duration * 0.5
            && end <= duration
            && (5. ..=1_200.).contains(&(end - start)))
        .then_some((*start, end, label.as_str()))
    })
}

/// Prefill a user-selected range, not an automatic intro classification.
#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn current_range(
    rows: &[(f64, String)],
    at: f64,
    duration: f64,
    reliable: bool,
) -> Option<(f64, f64)> {
    if !reliable || !at.is_finite() || !duration.is_finite() {
        return None;
    }
    let i = rows.partition_point(|(t, _)| *t <= at).checked_sub(1)?;
    let from = rows[i].0;
    let until = rows.get(i + 1)?.0;
    (from >= 0. && until <= duration && (2. ..=120.).contains(&(until - from)))
        .then_some((from, until))
}

/// Previous or next chapter from `at`, as Shift+Page Up/Down. Back goes to
/// the start of the current chapter unless it began under two seconds ago.
pub(crate) fn step(chapters: &[(f64, String)], at: f64, forward: bool) -> Option<(f64, &str)> {
    if forward {
        chapters
            .iter()
            .find(|(t, _)| *t > at + 0.5)
            .map(|(t, name)| (*t, name.as_str()))
    } else {
        chapters
            .iter()
            .rev()
            .find(|(t, _)| *t < at - 2.)
            .map(|(t, name)| (*t, name.as_str()))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn steps_between_chapters() {
        let c = vec![(0., "A".to_string()), (60., "B".into()), (120., "C".into())];
        assert_eq!(super::step(&c, 30., true), Some((60., "B")));
        assert_eq!(super::step(&c, 59.8, true), Some((120., "C")));
        assert_eq!(super::step(&c, 130., true), None);
        assert_eq!(super::step(&c, 61., false), Some((0., "A")));
        assert_eq!(super::step(&c, 70., false), Some((60., "B")));
        assert_eq!(super::step(&c, 1., false), None);
    }

    use super::*;

    #[test]
    fn duplicate_incomplete_or_unsorted_table_can_navigate_but_not_infer() {
        let original = [
            (0., "Cold open".to_string()),
            (3., "Opening Titles".to_string()),
            (3., "Act I".to_string()),
            (7., "Act II".to_string()),
        ];
        let mut rows = original.to_vec();
        let reliable = prepare(&mut rows, true);
        assert!(!reliable);
        assert_eq!(
            rows.iter().map(|r| r.0).collect::<Vec<_>>(),
            vec![0., 3., 7.]
        );
        assert!(opening(&rows, 22., reliable).is_none());
        let mut incomplete = original[..2].to_vec();
        incomplete.push((7., "Act II".into()));
        let reliable = prepare(&mut incomplete, false);
        assert!(!reliable);
        assert!(opening(&incomplete, 22., reliable).is_none());
        let mut unordered = vec![
            original[1].clone(),
            original[0].clone(),
            original[3].clone(),
        ];
        let reliable = prepare(&mut unordered, true);
        assert!(!reliable);
        assert!(opening(&unordered, 22., reliable).is_none());
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn generic_chapter_can_prefill_but_does_not_classify_an_intro() {
        let rows = [
            (0., "Chapter 1".into()),
            (179.5, "Chapter 2".into()),
            (239.4, "Chapter 3".into()),
        ];
        assert_eq!(
            current_range(&rows, 181., 2700., true),
            Some((179.5, 239.4))
        );
        assert!(opening(&rows, 2700., true).is_none());
        assert!(current_range(&rows, 243., 2700., true).is_none());
        assert!(current_range(&rows, 181., 2700., false).is_none());
    }

    #[test]
    fn opening_needs_early_named_start_and_real_following_boundary() {
        let mut rows = vec![
            (0., "Cold open".into()),
            (3., "Opening Titles".into()),
            (6., "Act I".into()),
        ];
        let reliable = prepare(&mut rows, true);
        let range = opening(&rows, 22., reliable).unwrap();
        assert_eq!(range, (3., 6., "Opening Titles"));
        assert!(opening(&rows[..2], 22., reliable).is_none());
        assert!(opening(&rows, 10., reliable).is_none());
        assert!(opening(&[(19., "End Credits".into())], 22., reliable).is_none());
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn closing_credits_run_to_the_next_chapter_or_the_end() {
        let rows = [
            (0., "Cold open".into()),
            (540., "Opening Titles".into()),
            (2400., "End Credits".into()),
            (2580., "Post-credits scene".into()),
        ];
        assert_eq!(
            closing(&rows, 2640., true),
            Some((2400., 2580., "End Credits"))
        );
        assert_eq!(
            closing(&rows[..3], 2640., true),
            Some((2400., 2640., "End Credits"))
        );
        assert!(closing(&rows, 2640., false).is_none());
        // Early "Ending" chapters and generic names are not credits.
        assert!(closing(&[(0., "Ending".into()), (10., "Act".into())], 2640., true).is_none());
        assert!(
            closing(
                &[(0., "A".into()), (2400., "Chapter 9".into())],
                2640.,
                true
            )
            .is_none()
        );
        // A long final act merely named "Ending" is not a credits roll.
        assert!(closing(&[(0., "A".into()), (1300., "Ending".into())], 2640., true).is_none());
    }
}
