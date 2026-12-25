use super::test_support::*;
use super::*;
use ocr_core::{Cause, CauseRating, EvidenceMark, GateRating, ProductDefect, ReasonRating};
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn outcome_mapping_covers_all_defects() {
    assert_eq!(
        MachineOutcome::from_product_defect(ProductDefect::Yes),
        MachineOutcome::Alarm
    );
    assert_eq!(
        MachineOutcome::from_product_defect(ProductDefect::No),
        MachineOutcome::Safe
    );
    assert_eq!(
        MachineOutcome::from_product_defect(ProductDefect::Unproven),
        MachineOutcome::Smoke
    );
    assert!(MachineOutcome::Safe.is_safe());
    assert!(!MachineOutcome::Smoke.is_safe());
    assert!(MachineOutcome::Smoke.label().contains("NOT SAFE"));
    assert!(MachineOutcome::Fire.label().contains("UNJUDGED"));
    assert_eq!(
        prompt_for_outcome(ProductDefect::Unproven),
        "SMOKE — unproven, NOT safe"
    );
    assert!(outcome_hint(MachineOutcome::Alarm).contains("alarm"));
    let label = machine_label("very-long-test-name", 42, MachineOutcome::Smoke);
    assert!(label.contains("#42"));
    assert!(label.contains('~'));
    assert_eq!(machine_label("jeos", 42, MachineOutcome::Fire), "jeos #42");
}

#[test]
fn existing_defects_last_judgment_wins_per_player() {
    let judgments = vec![
        sample_judgment("alice", ProductDefect::Yes),
        sample_judgment("bob", ProductDefect::No),
        sample_judgment("alice", ProductDefect::Unproven),
    ];
    let defects = existing_job_defects(&judgments, "alice");
    assert_eq!(defects.get(&42), Some(&ProductDefect::Unproven));
    assert_eq!(score_for_player(&judgments, "alice"), 0);
    let mut evidenced = sample_judgment("alice", ProductDefect::Yes);
    evidenced.evidence_mark = Some(EvidenceMark::LogLineRange {
        file: "autoinst-log.txt".to_string(),
        start_line: 2,
        end_line: 3,
    });
    assert_eq!(score_for_player(&[evidenced.clone()], "alice"), 10);
    assert_eq!(outcome_from_judgment(&evidenced), MachineOutcome::Alarm);
}

#[test]
fn layout_centers_rows_and_respects_incomplete_last_row() {
    assert!(layout_positions(0, 5, 4.0, 4.0).is_empty());
    let positions = layout_positions(7, 5, 4.0, 6.0);
    assert_eq!(positions.len(), 7);
    assert_eq!(positions[0], [-8.0, 0.0, -3.0]);
    assert_eq!(positions[4], [8.0, 0.0, -3.0]);
    assert_eq!(positions[5], [-2.0, 0.0, 3.0]);
    assert_eq!(positions[6], [2.0, 0.0, 3.0]);
}

#[test]
fn pick_machine_hits_box_and_ignores_behind() {
    let positions = vec![[0.0, 0.0, 0.0], [5.0, 0.0, 0.0]];
    assert_eq!(
        pick_machine([0.0, 1.5, 8.0], [0.0, 0.0, -1.0], &positions, 10.0),
        Some(0)
    );
    assert_eq!(
        pick_machine([0.0, 1.5, 8.0], [0.0, 0.0, -1.0], &positions, 3.0),
        None
    );
    assert_eq!(
        pick_machine([5.0, 1.5, 8.0], [0.0, 0.0, -1.0], &positions, 10.0),
        Some(1)
    );
    assert_eq!(
        pick_machine([0.0, 1.5, -8.0], [0.0, 0.0, -1.0], &positions, 10.0),
        None
    );
    assert_eq!(
        pick_machine([0.0, 1.5, 8.0], [0.0, 0.0, 0.0], &positions, 10.0),
        None
    );
    assert_eq!(
        pick_machine([0.0, 1.5, 8.0], [0.0, 1.0, 0.0], &positions, 10.0),
        None
    );
}

#[test]
fn labels_show_only_when_near_or_aimed() {
    assert!(should_show_label(4.0, false));
    assert!(should_show_label(20.0, true));
    assert!(!should_show_label(12.0, false));
}

#[test]
fn collision_detects_machine_footprints() {
    let machines = vec![[0.0, 0.0, 0.0]];
    assert!(blocked_by_machine([0.0, 0.0], &machines, 0.5));
    assert!(!blocked_by_machine([3.0, 0.0], &machines, 0.5));
}

#[test]
fn ui_label_box_centers_above_anchor() {
    let (left, top, width, height) = ui_label_box((100.0, 200.0), "ab\ncdef", 8.0, 16.0);
    assert_eq!(width, 4.0 * 8.0 + 14.0);
    assert_eq!(height, 2.0 * 16.0 + 10.0);
    assert_eq!(left, 100.0 - width / 2.0);
    assert_eq!(top, 200.0 - height);
    let (_, _, min_width, min_height) = ui_label_box((0.0, 0.0), "", 8.0, 16.0);
    assert_eq!(min_width, 40.0);
    assert_eq!(min_height, 26.0);
}

#[test]
fn wrapped_rows_matches_wrap_text_for_log_shaping() {
    for width in [1, 2, 5, 11, 68] {
        for text in [
            "",
            "line one\nline two",
            "hello world again",
            "abcdefghij",
            "a\r\nb",
            "äöüß",
            "x",
            "  leading and trailing  ",
            "one two three four five six",
        ] {
            assert_eq!(wrapped_rows(text, width), wrap_text(text, width).len());
        }
    }
    assert_eq!(
        find_failure_line(&[
            "warn first".to_string(),
            "Test Died here".to_string(),
            "[error] later".to_string()
        ]),
        Some(1)
    );
    assert_eq!(
        find_failure_line(&["[error] first".to_string(), "timeout second".to_string()]),
        Some(0)
    );
    assert_eq!(find_failure_line(&["nothing".to_string()]), None);
}

#[test]
fn wrap_text_breaks_words_and_long_tokens() {
    assert_eq!(
        wrap_text("hello world again", 11),
        vec!["hello world".to_string(), "again".to_string()]
    );
    assert_eq!(
        wrap_text("abcdefghij", 4),
        vec!["abcd".to_string(), "efgh".to_string(), "ij".to_string()]
    );
    assert_eq!(
        wrap_text("a\n\nb", 5),
        vec!["a".to_string(), String::new(), "b".to_string()]
    );
    assert_eq!(
        wrap_text("äöüß", 2),
        vec!["äö".to_string(), "üß".to_string()]
    );
    assert_eq!(wrap_text("x", 0), vec!["x".to_string()]);
    assert_eq!(
        wrap_text("a\r\nb", 5),
        vec!["a".to_string(), "b".to_string()]
    );
}

#[test]
fn cycle_index_wraps_in_both_directions() {
    assert_eq!(cycle_index(0, 1, 3), 1);
    assert_eq!(cycle_index(2, 1, 3), 0);
    assert_eq!(cycle_index(0, -1, 3), 2);
    assert_eq!(cycle_index(5, 0, 0), 0);
    assert_eq!(cycle_index(1, 5, 4), 2);
}

#[test]
fn select_log_range_normalizes_order() {
    assert_eq!(select_log_range(3, 7), (3, 7));
    assert_eq!(select_log_range(9, 4), (4, 9));
    assert_eq!(select_log_range(0, 0), (1, 1));
}

#[test]
fn scroll_clamps_to_content_bounds() {
    assert_eq!(clamped_scroll(0.0, 20.0, 100.0, 30.0), 20.0);
    assert_eq!(clamped_scroll(65.0, 20.0, 100.0, 30.0), 70.0);
    assert_eq!(clamped_scroll(10.0, -50.0, 100.0, 30.0), 0.0);
    assert_eq!(clamped_scroll(5.0, 10.0, 20.0, 50.0), 0.0);
}

#[test]
fn rect_from_normalized_converts_to_top_left_pixels() {
    assert_eq!(
        rect_from_normalized((-0.5, -0.5), (0.5, 0.5), (200, 100)),
        Some((0, 0, 200, 100))
    );
    assert_eq!(
        rect_from_normalized((0.0, 0.0), (-0.5, -0.5), (200, 100)),
        Some((0, 0, 100, 50))
    );
    assert_eq!(
        rect_from_normalized((-0.3, 0.1), (0.3, -0.1), (100, 50)),
        Some((20, 20, 60, 10))
    );
    assert_eq!(
        rect_from_normalized((0.2, 0.2), (0.2, 0.2), (100, 100)),
        None
    );
    assert_eq!(rect_from_normalized((-0.5, -0.5), (0.5, 0.5), (0, 0)), None);
    assert_eq!(
        rect_from_normalized((-2.0, -2.0), (2.0, 2.0), (10, 10)),
        Some((0, 0, 10, 10))
    );
}

#[test]
fn drag_fraction_rect_normalizes_to_unit_square() {
    assert_eq!(
        drag_fraction_rect((-0.5, -0.5), (50.0, 20.0), (100.0, 40.0)),
        (0.0, 0.0, 0.5, 0.5)
    );
    assert_eq!(
        drag_fraction_rect((0.5, 0.5), (-100.0, -40.0), (100.0, 40.0)),
        (0.0, 0.0, 1.0, 1.0)
    );
    assert_eq!(
        drag_fraction_rect((0.0, 0.0), (10.0, 10.0), (0.0, 0.0)),
        (0.5, 0.5, 0.0, 0.0)
    );
    let (left, top, width, height) =
        drag_fraction_rect((0.2, 0.1), (-1000.0, 1000.0), (100.0, 100.0));
    assert!((left - 0.0).abs() < 1e-5);
    assert!((top - 0.6).abs() < 1e-5);
    assert!((width - 0.7).abs() < 1e-5);
    assert!((height - 0.4).abs() < 1e-5);
}

#[test]
fn note_editing_filters_control_chars_and_caps_length() {
    let mut note = String::new();
    push_note_char(&mut note, 'a');
    push_note_char(&mut note, '\n');
    push_note_char(&mut note, 'b');
    assert_eq!(note, "ab");
    pop_note_char(&mut note);
    assert_eq!(note, "a");
    for _ in 0..350 {
        push_note_char(&mut note, 'x');
    }
    assert_eq!(note.chars().count(), 300);
}

#[test]
fn letterbox_mapping_respects_aspect_fit_and_bars() {
    let image = (1024, 768);
    let viewport = (800.0, 800.0);
    assert_eq!(
        letterbox_rect_f32((-0.5, -0.5), (0.5, 0.5), viewport, image),
        Some((0, 0, 1024, 768))
    );
    assert_eq!(
        letterbox_rect_f32((-0.5, -0.5), (0.5, -0.4), viewport, image),
        None
    );
    assert_eq!(
        letterbox_rect_f32((-0.5, -0.375), (0.5, 0.0), viewport, image),
        Some((0, 0, 1024, 384))
    );
    assert_eq!(
        letterbox_rect_f32((-0.25, 0.0), (0.25, 0.25), viewport, image),
        Some((256, 384, 512, 256))
    );
    let pillarbox = (600.0, 800.0);
    assert_eq!(
        letterbox_rect_f32((-0.5, -0.5), (0.5, 0.5), pillarbox, image),
        Some((0, 0, 1024, 768))
    );
    assert_eq!(
        letterbox_rect_f32((0.0, 0.0), (0.5, 0.5), pillarbox, image),
        Some((512, 384, 512, 384))
    );
    assert_eq!(
        letterbox_rect_f32((-0.5, -0.5), (0.5, 0.5), (0.0, 100.0), image),
        None
    );
    assert_eq!(
        letterbox_rect_f32((-0.5, -0.5), (0.5, 0.5), viewport, (0, 0)),
        None
    );
}

#[test]
fn evidence_marks_use_selected_range_and_file() {
    assert_eq!(
        log_evidence_mark("autoinst-log.txt", 4, 2),
        EvidenceMark::LogLineRange {
            file: "autoinst-log.txt".to_string(),
            start_line: 2,
            end_line: 4,
        }
    );
}

#[test]
fn fit_size_preserves_aspect_and_caps_to_box() {
    assert_eq!(fit_size((800, 600), 400.0, 300.0), (400.0, 300.0));
    assert_eq!(fit_size((400, 800), 300.0, 300.0), (150.0, 300.0));
    assert_eq!(fit_size((100, 100), 400.0, 300.0), (100.0, 100.0));
    assert_eq!(fit_size((0, 0), 400.0, 300.0), (400.0, 300.0));
}

#[test]
fn job_url_trims_trailing_slash() {
    assert_eq!(
        job_url("https://openqa.opensuse.org/", 123),
        "https://openqa.opensuse.org/tests/123"
    );
    assert_eq!(job_url("http://localhost", 7), "http://localhost/tests/7");
}

#[test]
fn pseudonym_is_deterministic_and_persisted() {
    assert_eq!(pseudonym_from_bytes(&[0, 0]), "amber-badger-0000");
    assert_eq!(pseudonym_from_bytes(&[1, 2]), "brisk-dingo-0000");
    assert_eq!(
        pseudonym_from_bytes(&[0, 0, 0x12, 0x34]),
        "amber-badger-1234"
    );
    assert_eq!(pseudonym_from_bytes(&[]), "amber-comet-0000");
    assert_ne!(
        pseudonym_from_bytes(&[0, 0, 0, 1]),
        pseudonym_from_bytes(&[0, 0, 0, 2])
    );
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("player");
    let generated = resolve_player(None, &file);
    assert!(!generated.is_empty());
    assert_eq!(resolve_player(None, &file), generated);
    assert_eq!(resolve_player(Some("alice"), &file), "alice");
    assert_eq!(resolve_player(Some("  "), &file), generated);
    let legacy = dir.path().join("legacy-player");
    fs::write(&legacy, "amber-badger\n").expect("write");
    assert_eq!(resolve_player(None, &legacy), "amber-badger");
}

#[test]
fn comment_ids_roundtrip_and_sidecar_path() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("state/comments.json");
    let mut ids = CommentIds::load(&path).expect("load missing");
    assert_eq!(ids.get("https://o3/", "alice", 42), None);
    ids.set("https://o3/", "alice", 42, 9);
    assert_eq!(ids.get("https://o3", "alice", 42), Some(9));
    ids.save(&path).expect("save");
    let mut temp = path.as_os_str().to_os_string();
    temp.push(".tmp");
    assert!(!PathBuf::from(temp).exists());
    let loaded = CommentIds::load(&path).expect("load saved");
    assert_eq!(loaded.get("https://o3", "alice", 42), Some(9));
    assert_eq!(
        comments_sidecar_path(Path::new("/tmp/judgments.jsonl")),
        PathBuf::from("/tmp/judgments.jsonl.comments.json")
    );
    let broken = dir.path().join("broken.json");
    fs::write(&broken, "{").expect("write");
    assert!(CommentIds::load(&broken).is_err());
    assert_eq!(fs::read_to_string(&broken).unwrap(), "{");
    assert!(CommentIds::load(dir.path()).is_err());
}

#[test]
fn cause_choices_follow_llm_agreement_rule() {
    assert_eq!(
        cause_choices(Some(true), Cause::Test),
        vec![CauseChoice::AgreeWithLlm]
    );
    assert_eq!(CauseChoice::AgreeWithLlm.rating(), CauseRating::Agree);
    let mismatch = cause_choices(Some(false), Cause::Test);
    assert_eq!(mismatch.len(), 3);
    assert_eq!(mismatch[0], CauseChoice::Keep(Cause::Test));
    assert_eq!(mismatch[0].rating(), CauseRating::DisagreeKeep);
    assert_eq!(mismatch[0].label(), "Keep my cause: test");
    assert_eq!(mismatch[1], CauseChoice::Revise(Cause::Infrastructure));
    assert_eq!(
        CauseChoice::Revise(Cause::Product).rating(),
        CauseRating::Revised(Cause::Product)
    );
    assert_eq!(
        CauseChoice::Revise(Cause::Product).label(),
        "Change to: product"
    );
    assert_eq!(cause_choices(None, Cause::Product).len(), 3);
    assert_eq!(
        CauseChoice::AgreeWithLlm.label(),
        "Agree with LLM classification"
    );
}

#[test]
fn rating_draft_requires_all_fields_and_trims_note() {
    let mut draft = RatingDraft::default();
    assert_eq!(draft.to_rating(), None);
    draft.cause = Some(CauseRating::Agree);
    assert_eq!(draft.to_rating(), None);
    draft.bisect = Some(GateRating::Right);
    assert_eq!(draft.to_rating(), None);
    draft.restart = Some(GateRating::Wrong);
    assert_eq!(draft.to_rating(), None);
    draft.reasons = Some(ReasonRating::Grounded);
    let rating = draft.to_rating().expect("rating");
    assert_eq!(rating.note, None);
    draft.note = "  note text \n".to_string();
    let rating = draft.to_rating().expect("rating");
    assert_eq!(rating.note.as_deref(), Some("note text"));
}

#[test]
fn toggles_cycle_through_choices() {
    assert_eq!(toggle_gate(None, GateRating::Right), GateRating::Right);
    assert_eq!(
        toggle_gate(Some(GateRating::Right), GateRating::Right),
        GateRating::Wrong
    );
    assert_eq!(
        toggle_gate(Some(GateRating::Wrong), GateRating::Wrong),
        GateRating::Right
    );
    assert_eq!(
        toggle_gate(Some(GateRating::Right), GateRating::Wrong),
        GateRating::Right
    );
    assert_eq!(flip_gate(None), GateRating::Right);
    assert_eq!(flip_gate(Some(GateRating::Right)), GateRating::Wrong);
    assert_eq!(flip_gate(Some(GateRating::Wrong)), GateRating::Right);
    assert_eq!(cycle_reason(None), ReasonRating::Grounded);
    assert_eq!(
        cycle_reason(Some(ReasonRating::Grounded)),
        ReasonRating::MissedCause
    );
    assert_eq!(
        cycle_reason(Some(ReasonRating::MissedCause)),
        ReasonRating::MadeUp
    );
    assert_eq!(
        cycle_reason(Some(ReasonRating::MadeUp)),
        ReasonRating::Grounded
    );
}
