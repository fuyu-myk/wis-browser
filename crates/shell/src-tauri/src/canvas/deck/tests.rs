use super::*;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\npixels";

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// A JPEG with only its start and a baseline frame header of `w` by `h`.
fn sized(w: u16, h: u16) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46];
    bytes.extend([0xFF, 0xC0, 0x00, 0x11, 0x08]);
    bytes.extend(h.to_be_bytes());
    bytes.extend(w.to_be_bytes());
    bytes.extend([0x03; 9]);
    bytes
}

fn page_line(w: u16, h: u16) -> String {
    let page = Emitted::Page {
        w: w.into(),
        h: h.into(),
        full: b64(&sized(w, h)),
        small: b64(&sized(400, 225)),
        lines: vec![(0.1, 0.1, 0.5, 0.05, "Title".into())],
        notes: Some("Say \u{0}hello".into()),
        build: None,
        transition: None,
    };
    serde_json::to_string(&page).unwrap() + "\n"
}

fn end_line(total: usize) -> String {
    serde_json::to_string(&Emitted::End { total }).unwrap() + "\n"
}

/// Keeps pictures by counting them, failing from `fail_at`-th onwards.
fn counting(fail_at: usize) -> Keeper {
    let kept = std::sync::atomic::AtomicUsize::new(0);
    Arc::new(move |_full, _small| {
        let n = kept.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n >= fail_at {
            return Err(refused(
                "This private workspace is holding as many images as it can.",
            ));
        }
        Ok(format!("{n:032x}"))
    })
}

async fn read(stream: String, keep: Keeper) -> (Vec<Slide>, Result<Ending, Stop>) {
    let mut slides = Vec::new();
    let ended = gather(stream.as_bytes(), &mut slides, keep).await;
    (slides, ended)
}

#[test]
fn decks_are_told_apart_by_their_head() {
    assert!(is_deck_request(
        r#"{"id":4,"op":"openDeck","kind":"pdf","data":"JVBERi0="}"#
    ));
    assert!(!is_deck_request(r#"{"id":4,"op":"openDecks"}"#));
    assert!(!is_deck_request(r#"{"id":4,"op":"save","doc":"openDeck"}"#));
}

#[test]
fn requests_name_their_kind_and_lend_their_file() {
    let envelope: Envelope =
        serde_json::from_str(r#"{"id":4,"op":"openDeck","kind":"pdf","data":"JVBERi0="}"#).unwrap();
    assert_eq!(envelope.kind, DeckKind::Pdf);
    assert!(matches!(envelope.data, Cow::Borrowed("JVBERi0=")));
    assert!(
        serde_json::from_str::<Envelope>(r#"{"id":4,"op":"openDeck","kind":"exe","data":""}"#)
            .is_err()
    );
}

#[test]
fn word_files_are_named_by_kind_and_told_by_their_first_bytes() {
    for (kind, named) in [("docx", DeckKind::Docx), ("doc", DeckKind::Doc)] {
        let text = format!(r#"{{"id":4,"op":"openDeck","kind":"{kind}","data":""}}"#);
        assert_eq!(serde_json::from_str::<Envelope>(&text).unwrap().kind, named);
    }
    assert!(fits(DeckKind::Docx, b"PK\x03\x04 the rest"));
    assert!(!fits(DeckKind::Docx, b"%PDF-1.7"));
    assert!(fits(
        DeckKind::Doc,
        b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1 the rest"
    ));
    assert!(!fits(DeckKind::Doc, b"\xD0\xCF"));
    assert_eq!(DeckKind::Docx.child_flag(), slides::DOCUMENT_FLAG);
    assert_eq!(DeckKind::Doc.child_flag(), slides::DOCUMENT_FLAG);
}

#[test]
fn a_renamed_file_opens_by_its_bytes_within_its_family() {
    const OLE: &[u8] = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1 the rest";
    const ZIP: &[u8] = b"PK\x03\x04 the rest";
    for kind in [DeckKind::Pptx, DeckKind::Ppt, DeckKind::Docx, DeckKind::Doc] {
        assert!(fits(kind, OLE) && fits(kind, ZIP), "{kind:?}");
        assert!(!fits(kind, b"%PDF-1.7"), "{kind:?}");
    }
}

#[test]
fn old_powerpoint_files_are_named_by_kind_and_told_by_their_first_bytes() {
    let text = r#"{"id":4,"op":"openDeck","kind":"ppt","data":""}"#;
    assert_eq!(
        serde_json::from_str::<Envelope>(text).unwrap().kind,
        DeckKind::Ppt
    );
    assert!(fits(
        DeckKind::Ppt,
        b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1 the rest"
    ));
    assert!(!fits(DeckKind::Ppt, b"\xD0\xCF"));
    assert_eq!(DeckKind::Ppt.child_flag(), slides::CHILD_FLAG);
}

#[test]
fn a_deck_keeps_text_only_up_to_its_budget() {
    let line = |n: usize| (0.0, 0.0, 1.0, 0.1, "x".repeat(n));
    let mut left = 10;
    assert_eq!(within(vec![line(4), line(4), line(4)], &mut left).len(), 2);
    assert_eq!(left, 0, "a line that does not fit ends the deck's text");
    assert!(within(vec![line(1)], &mut left).is_empty());
}

#[test]
fn a_jpeg_says_its_size_in_its_frame_header() {
    assert_eq!(jpeg_size(&sized(2048, 1152)), Some((2048, 1152)));
    let mut progressive = sized(400, 225);
    progressive[9] = 0xC2;
    assert_eq!(jpeg_size(&progressive), Some((400, 225)));
    let mut table = sized(9, 9);
    table[9] = 0xC4;
    assert_eq!(jpeg_size(&table), None);
    assert_eq!(jpeg_size(&[0xFF, 0xD8, 0xFF, 0xC0, 0x00]), None);
    assert_eq!(jpeg_size(b"not a jpeg"), None);
}

#[test]
fn only_jpegs_within_their_limit_are_kept() {
    assert!(picture(&b64(&sized(4, 4)), 100).is_some());
    assert!(picture(&b64(PNG), 100).is_none());
    assert!(picture(&b64(&sized(4, 4)), 3).is_none());
    assert!(picture("not base64!", 100).is_none());
}

#[test]
fn pictures_must_be_the_size_the_renderer_said() {
    let full = picture(&b64(&sized(2048, 1152)), MAX_FULL_BYTES).unwrap();
    let small = picture(&b64(&sized(400, 225)), MAX_SMALL_BYTES).unwrap();
    assert!(checked_sizes(&full, &small, 2048, 1152));
    assert!(!checked_sizes(&full, &small, 2048, 1000));
    let huge = picture(&b64(&sized(60_000, 60_000)), MAX_FULL_BYTES).unwrap();
    assert!(!checked_sizes(&huge, &small, 60_000, 60_000));
    let big_preview = picture(&b64(&sized(2048, 1152)), MAX_SMALL_BYTES).unwrap();
    assert!(!checked_sizes(&full, &big_preview, 2048, 1152));
}

#[test]
fn a_deck_stores_only_so_much() {
    let mut budget = Budget::default();
    assert!(budget.take(MAX_STORED - 10));
    assert!(budget.take(10));
    assert!(!budget.take(1));
}

#[cfg(target_os = "macos")]
#[test]
fn the_renderer_s_memory_can_be_read() {
    let mine = footprint(std::process::id()).unwrap();
    assert!(mine > 1024 * 1024 && mine < MAX_FOOTPRINT);
}

#[test]
fn the_renderer_s_text_is_tidied_again() {
    let long = "z".repeat(1000);
    let made = slide(
        "a".repeat(32),
        2048,
        1152,
        vec![
            (-1.0, 0.5, 2.0, 0.1, format!(" {long} ")),
            (0.1, 0.1, 0.1, 0.1, "\n".into()),
        ],
        Some(format!("  Say\u{7}  {}  ", "n".repeat(MAX_NOTE_CHARS))),
        None,
    );
    assert_eq!(made.lines.len(), 1);
    let notes = made.notes.unwrap();
    assert!(notes.starts_with("Say  n") && notes.chars().count() <= MAX_NOTE_CHARS);
    assert_eq!(
        slide("d".repeat(32), 2, 1, vec![], Some(" \n ".into()), None).notes,
        None
    );
    assert_eq!((made.lines[0].0, made.lines[0].2), (0.0, 1.0));
    assert!(made.lines[0].4.len() < long.len());
}

#[tokio::test]
async fn a_whole_file_opens_with_its_page_count() {
    let stream = page_line(2048, 1152) + &page_line(2048, 1152) + &end_line(7);
    let (slides, ended) = read(stream, counting(usize::MAX)).await;
    assert_eq!(slides.len(), 2);
    assert_eq!(ended.unwrap(), Ending::End(7));
    let opened = outcome(slides, Ok(Ending::End(7))).unwrap();
    assert!(matches!(
        opened,
        Outcome::Opened {
            total: 7,
            stopped: None,
            ..
        }
    ));
}

#[tokio::test]
async fn a_renderer_that_breaks_off_keeps_what_came() {
    let cut = page_line(2048, 1152) + r#"{"kind":"page","w":2"#;
    let (slides, ended) = read(cut, counting(usize::MAX)).await;
    assert_eq!(slides.len(), 1);
    let opened = outcome(slides, ended).unwrap();
    assert!(matches!(
        &opened,
        Outcome::Opened {
            total: 1,
            stopped: Some(_),
            ..
        }
    ));

    let (none, ended) = read(String::new(), counting(usize::MAX)).await;
    assert_eq!(outcome(none, ended).unwrap(), Outcome::Unreadable);
}

fn built_line(from: usize) -> String {
    let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
    png.extend(200u32.to_be_bytes());
    png.extend(100u32.to_be_bytes());
    let mut page: Emitted = serde_json::from_str(page_line(2048, 1152).trim()).unwrap();
    if let Emitted::Page { build, .. } = &mut page {
        *build = Some(layers::PageBuild {
            steps: 1,
            base: b64(&sized(2048, 1152)),
            layers: vec![layers::PageLayer {
                png: b64(&png),
                at: [0.1, 0.1, 0.5, 0.2],
                from,
                until: None,
                enter: None,
                leave: None,
            }],
        });
    }
    serde_json::to_string(&page).unwrap() + "\n"
}

#[tokio::test]
async fn a_slide_s_builds_are_kept_with_it() {
    let (slides, ended) = read(built_line(1) + &end_line(1), counting(usize::MAX)).await;
    assert!(matches!(ended, Ok(Ending::End(1))));
    let build = slides[0].build.as_ref().expect("a build");
    assert_eq!(slides[0].image.id, format!("{:032x}", 0));
    assert_eq!(
        build.base,
        SlideImage {
            id: format!("{:032x}", 1),
            w: 2048,
            h: 1152
        }
    );
    assert_eq!(
        build.layers[0].image,
        SlideImage {
            id: format!("{:032x}", 2),
            w: 200,
            h: 100
        }
    );
    assert_eq!(
        (build.steps, build.layers[0].from, build.layers[0].at),
        (1, 1, [0.1, 0.1, 0.5, 0.2])
    );

    let (slides, ended) = read(built_line(5) + &end_line(1), counting(usize::MAX)).await;
    assert!(slides.is_empty() && matches!(ended, Err(Stop::Broken(_))));
}

#[tokio::test]
async fn a_build_that_cannot_be_kept_leaves_its_slide() {
    let (slides, ended) = read(built_line(1) + &end_line(1), counting(1)).await;
    assert!(matches!(ended, Ok(Ending::End(1))), "{ended:?}");
    assert_eq!(slides.len(), 1);
    assert_eq!(slides[0].build, None);
}

#[tokio::test]
async fn a_renderer_that_lies_is_stopped() {
    let wrong_size = page_line(2048, 1152).replace(r#""h":1152"#, r#""h":1000"#);
    let (slides, ended) = read(wrong_size + &end_line(1), counting(usize::MAX)).await;
    assert!(slides.is_empty() && matches!(ended, Err(Stop::Broken(_))));

    let png = serde_json::to_string(&Emitted::Page {
        w: 2048,
        h: 1152,
        full: b64(PNG),
        small: b64(PNG),
        lines: vec![],
        notes: None,
        build: None,
        transition: None,
    })
    .unwrap()
        + "\n";
    let (_, ended) = read(png, counting(usize::MAX)).await;
    assert!(matches!(ended, Err(Stop::Broken(_))));

    let transition = |toward| {
        let page = page_line(2048, 1152);
        let at = page.rfind('}').expect("an object");
        format!(
            r#"{},"transition":{{"effect":"push","toward":{toward},"dur":750}}}}"#,
            &page[..at]
        ) + "\n"
    };
    let (slides, ended) = read(transition("[0,-1]") + &end_line(1), counting(usize::MAX)).await;
    assert!(matches!(ended, Ok(Ending::End(1))));
    assert_eq!(
        slides[0].transition.map(|t| t.effect),
        Some(layers::Change::Push { toward: [0, -1] })
    );
    let (slides, ended) = read(transition("[1,1]") + &end_line(1), counting(usize::MAX)).await;
    assert!(slides.is_empty() && matches!(ended, Err(Stop::Broken(_))));

    let too_many = page_line(2048, 1152).repeat(MAX_SLIDES + 1) + &end_line(MAX_SLIDES + 1);
    let (slides, ended) = read(too_many, counting(usize::MAX)).await;
    assert_eq!(slides.len(), MAX_SLIDES);
    assert!(matches!(ended, Err(Stop::Broken(_))));
}

#[tokio::test]
async fn a_store_that_fills_up_says_why_and_keeps_what_fit() {
    let stream = page_line(2048, 1152).repeat(3) + &end_line(3);
    let (slides, ended) = read(stream.clone(), counting(2)).await;
    assert_eq!(slides.len(), 2);
    match outcome(slides, ended).unwrap() {
        Outcome::Opened { stopped, .. } => {
            assert_eq!(
                stopped.as_deref(),
                Some("This private workspace is holding as many images as it can.")
            )
        }
        other => panic!("{other:?}"),
    }
    let (none, ended) = read(stream, counting(0)).await;
    match outcome(none, ended) {
        Err(WisError::InvalidInput { message }) => {
            assert!(message.contains("private workspace"))
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn locked_slow_and_greedy_files_say_so() {
    assert_eq!(
        outcome(vec![], Ok(Ending::Locked)).unwrap(),
        Outcome::Locked
    );
    assert!(outcome(vec![], Err(Stop::Slow)).is_err());
    assert!(outcome(vec![], Err(Stop::Memory)).is_err());
    let kept = vec![slide("c".repeat(32), 2, 1, vec![], None, None)];
    assert!(matches!(
        outcome(kept, Err(Stop::Slow)).unwrap(),
        Outcome::Opened {
            total: 1,
            stopped: Some(_),
            ..
        }
    ));
    let huge = vec![slide("c".repeat(32), 2, 1, vec![], None, None)];
    assert!(matches!(
        outcome(huge, Ok(Ending::End(usize::MAX))).unwrap(),
        Outcome::Opened {
            total: MAX_TOTAL,
            ..
        }
    ));
}

#[tokio::test]
async fn files_that_are_not_pdfs_or_too_large_never_reach_a_renderer() {
    let tab = CanvasTab {
        workspace: wis_core::WorkspaceId::new(),
        private: true,
    };
    let open = |bytes| open(tab, "tab-deck-test", DeckKind::Pdf, bytes);
    assert_eq!(
        open(b"not a pdf".to_vec()).await.unwrap(),
        Outcome::Unreadable
    );
    assert!(open(vec![0; MAX_BYTES + 1]).await.is_err());
}

#[test]
fn opened_decks_reach_the_page_tagged() {
    let opened = Outcome::Opened {
        slides: vec![slide(
            "b".repeat(32),
            2,
            1,
            vec![(0.5, 0.5, 0.1, 0.1, "Hi".into())],
            Some("Say hi".into()),
            None,
        )],
        total: 3,
        stopped: None,
    };
    assert_eq!(
        serde_json::to_value(opened).unwrap(),
        json!({
            "status": "opened",
            "slides": [{ "image": { "id": "b".repeat(32), "w": 2, "h": 1 }, "lines": [[0.5, 0.5, 0.1, 0.1, "Hi"]], "notes": "Say hi" }],
            "total": 3
        })
    );
    assert_eq!(
        serde_json::to_value(Outcome::Locked).unwrap(),
        json!({ "status": "locked" })
    );
}
