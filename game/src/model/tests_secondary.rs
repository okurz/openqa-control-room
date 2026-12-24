use super::test_support::*;
use super::*;
use ocr_core::{NeedleArea, QUESTIONS, Question, Severity};

#[test]
fn fact_rows_include_selected_settings() {
    let snapshot = sample_snapshot();
    let rows = fact_rows(&snapshot);
    assert!(rows.contains(&("Job".to_string(), "42".to_string())));
    assert!(rows.contains(&("Result".to_string(), "failed".to_string())));
    assert!(rows.contains(&("Novelty".to_string(), "new".to_string())));
    assert!(rows.contains(&("DISTRI".to_string(), "opensuse".to_string())));
    assert!(!rows.iter().any(|(key, _)| key == "IGNORED"));
    let mut plain = sample_snapshot();
    plain.group = None;
    plain.test = None;
    assert!(fact_rows(&plain).contains(&("Group".to_string(), "unknown".to_string())));
}

#[test]
fn log_sources_pick_module_then_serial() {
    let snapshot = sample_snapshot();
    let sources = log_sources(&snapshot);
    assert_eq!(sources.len(), 2);
    assert_eq!(sources[0].file, "excerpt:autoinst-log.txt");
    assert_eq!(sources[0].mark_file(), "excerpt:autoinst-log.txt");
    assert!(sources[0].label.contains("install_only"));
    assert!(sources[0].label.contains("excerpt-relative"));
    assert_eq!(sources[0].original_line(0), 1);
    assert_eq!(sources[0].lines, vec!["line one", "line two"]);
    assert_eq!(sources[1].file, "excerpt:serial-log.txt");
    assert_eq!(sources[1].original_line(1), 2);
    let mut empty = sample_snapshot();
    empty.failing_modules.clear();
    empty.serial_log_excerpt = None;
    assert!(log_sources(&empty).is_empty());
    let mut with_meta = sample_snapshot();
    if let Some(module) = with_meta.failing_modules.first_mut() {
        module.autoinst_log_file = Some("autoinst-log.txt".to_string());
        module.autoinst_log_start_line = Some(100);
    }
    with_meta.serial_log_file = Some("serial_terminal.txt".to_string());
    with_meta.serial_log_start_line = Some(50);
    let sources = log_sources(&with_meta);
    assert_eq!(sources[0].file, "autoinst-log.txt");
    assert_eq!(sources[0].mark_file(), "autoinst-log.txt");
    assert_eq!(sources[0].original_line(2), 102);
    assert_eq!(sources[1].file, "serial_terminal.txt");
    assert_eq!(sources[1].original_line(0), 50);
}

#[test]
fn step_entries_list_all_steps_and_prefer_text_data() {
    let snapshot = sample_snapshot();
    let entries = step_entries(&snapshot);
    assert_eq!(entries.len(), 2);
    assert!(entries[0].contains("#2 [fail] boot"));
    assert!(entries[0].contains("boom"));
    assert!(entries[1].contains("#1 [ok]"));
    let mut with_more = sample_snapshot();
    if let Some(module) = with_more.failing_modules.first_mut() {
        for index in 0..5 {
            module.details.push(ocr_core::StepDetail {
                num: Some(10 + index),
                result: Some("ok".to_string()),
                text: Some(format!("extra {index}")),
                ..Default::default()
            });
        }
    }
    let entries = step_entries(&with_more);
    assert_eq!(entries.len(), 7);
    assert!(entries.iter().any(|entry| entry.contains("extra 4")));
    let mut preferred = sample_snapshot();
    if let Some(detail) = preferred
        .failing_modules
        .first_mut()
        .and_then(|module| module.details.first_mut())
    {
        detail.text_data = Some("full output".to_string());
    }
    let entries = step_entries(&preferred);
    assert!(entries[0].contains("full output"));
    assert!(!entries[0].contains("boom"));
}

#[test]
fn screenshot_and_needle_selection_prefer_failing_step() {
    let snapshot = sample_snapshot();
    assert_eq!(failing_screenshot_index(&snapshot), Some(1));
    assert_eq!(needle_for_screenshot(&snapshot, 1), Some(1));
    let mut no_details = sample_snapshot();
    no_details.failing_modules.clear();
    assert_eq!(failing_screenshot_index(&no_details), Some(1));
    no_details.screenshots.clear();
    assert_eq!(failing_screenshot_index(&no_details), None);
    let mut single_needle = sample_snapshot();
    single_needle.failing_modules.clear();
    single_needle.needle_images = vec!["needles/only.png".to_string()];
    assert_eq!(needle_for_screenshot(&single_needle, 1), Some(0));
    single_needle.needle_images.clear();
    assert_eq!(needle_for_screenshot(&single_needle, 1), None);
}

#[test]
fn choices_and_post_host_helpers() {
    assert!(!post_host_configured(None));
    assert!(!post_host_configured(Some("  ")));
    assert!(post_host_configured(Some("http://localhost")));
    assert_eq!(missing_reason_choices().len(), 3);
    assert_eq!(severity_choices()[1].0, Severity::NonCritical);
    assert_eq!(QUESTIONS.len(), 3);
    let question: &Question = &QUESTIONS[0];
    assert!(!question.prompt.is_empty());
    assert_eq!(
        wall_text("one two", 4),
        vec!["one".to_string(), "two".to_string()]
    );
}

#[test]
fn failure_line_prefers_strong_markers() {
    let lines = vec![
        "info timeout=10".to_string(),
        "debug no change".to_string(),
        "info # Test died: no candidate needle".to_string(),
        "warn check_asserted_screen".to_string(),
    ];
    assert_eq!(find_failure_line(&lines), Some(2));
    let weak = vec![
        "debug progress".to_string(),
        "[warn] backend mismatch".to_string(),
    ];
    assert_eq!(find_failure_line(&weak), Some(1));
    let clean = vec!["all good".to_string()];
    assert_eq!(find_failure_line(&clean), None);
    let early_warning = vec![
        "warn check_asserted_screen".to_string(),
        "[info] still running".to_string(),
        "::: Test died: needle mismatch".to_string(),
    ];
    assert_eq!(find_failure_line(&early_warning), Some(2));
}

#[test]
fn log_scroll_offset_counts_wrapped_rows() {
    let lines = vec![
        "first line".to_string(),
        "a very long line that wraps into several rows".to_string(),
        "Test died: needle mismatch".to_string(),
    ];
    let long_rows = wrap_text(&lines[1], 12).len() as f32;
    let offset = log_scroll_offset(&lines, 2, 12, 16.0, 2.0, 4.0);
    let expected = 16.0 + 2.0 + long_rows * 16.0 + 2.0 - 4.0;
    assert_eq!(offset, expected);
    assert_eq!(log_scroll_offset(&lines, 0, 12, 16.0, 2.0, 4.0), 0.0);
    let third_rows = wrap_text(&lines[2], 12).len() as f32;
    assert_eq!(
        log_scroll_offset(&lines, 10, 12, 16.0, 2.0, 4.0),
        16.0 + 2.0 + long_rows * 16.0 + 2.0 + third_rows * 16.0 + 2.0 - 4.0
    );
}

#[test]
fn reflow_joins_prose_and_keeps_lists_and_code() {
    assert_eq!(
        reflow_paragraphs("alpha beta\ngamma delta.\n\nnext", 40),
        vec![
            "alpha beta gamma delta.".to_string(),
            String::new(),
            "next".to_string()
        ]
    );
    assert_eq!(
        reflow_paragraphs("* item one\n* item two", 40),
        vec!["* item one".to_string(), "* item two".to_string()]
    );
    assert_eq!(
        reflow_paragraphs("1. first item\n2. second item", 40),
        vec!["1. first item".to_string(), "2. second item".to_string()]
    );
    let wrapped = reflow_paragraphs("* alpha beta gamma delta", 12);
    assert_eq!(wrapped[0], "* alpha beta");
    assert!(wrapped[1].starts_with("  "));
    assert_eq!(
        reflow_paragraphs("prose\n    code line\n\tindented\nmore", 40),
        vec![
            "prose".to_string(),
            "    code line".to_string(),
            "\tindented".to_string(),
            "more".to_string()
        ]
    );
    assert_eq!(
        reflow_paragraphs("* item\ncontinuation text", 40),
        vec!["* item continuation text".to_string()]
    );
}

#[test]
fn reveal_text_reflows_once_with_lists_preserved() {
    let mut llm = sample_llm();
    llm.summary = "first line\nsecond line\n\n* bullet one\n* bullet two".to_string();
    llm.raw = "**LLM Investigation summary:** Test issue\n\nline one\nline two with the last word.\n\n* item a\n* item b".to_string();
    let text = reveal_text(&llm, 80);
    assert!(text.contains("first line second line"));
    assert!(text.contains("* bullet one\n* bullet two"));
    assert!(text.contains("LLM: classification: test"));
    assert!(!text.contains("Raw comment:"));
    assert!(!text.contains("line one line two"));
}

#[test]
fn reveal_text_falls_back_to_raw_without_summary() {
    let mut llm = sample_llm();
    llm.summary = String::new();
    llm.raw = "unparsed line one\nline two with the last word.".to_string();
    let text = reveal_text(&llm, 80);
    assert!(text.contains("Raw comment:"));
    assert!(text.contains("unparsed line one line two with the last word."));
    assert!(!text.contains("Summary:"));
}

#[test]
fn first_failed_step_index_selects_failure_and_entries_include_earlier() {
    let mut snapshot = sample_snapshot();
    if let Some(module) = snapshot.failing_modules.first_mut() {
        module.details.insert(
            0,
            ocr_core::StepDetail {
                num: Some(1),
                result: Some("ok".to_string()),
                text_data: Some("early ok output".to_string()),
                ..Default::default()
            },
        );
        module.details[1].num = Some(2);
        module.details.push(ocr_core::StepDetail {
            num: Some(3),
            result: Some("ok".to_string()),
            text_data: Some("late ok output".to_string()),
            ..Default::default()
        });
    }
    let entries = step_entries(&snapshot);
    assert!(entries[0].contains("early ok output"));
    assert!(entries.iter().any(|entry| entry.contains("late ok output")));
    let steps = timeline_steps(&snapshot);
    assert_eq!(first_failed_step_index(&steps), 1);
}

#[test]
fn evidence_sizing_scales_with_window() {
    let small = evidence_sizing(1280.0, 800.0);
    let large = evidence_sizing(1920.0, 1080.0);
    assert!(large.panel_height > small.panel_height * 1.3);
    assert!(large.image_max_width > small.image_max_width * 1.3);
    assert!(large.image_max_height > small.image_max_height * 1.3);
    let tiny = evidence_sizing(100.0, 100.0);
    assert!(tiny.panel_height >= 180.0);
    assert!(tiny.image_max_width >= 80.0);
    assert!(tiny.image_max_height >= 80.0);
}

#[test]
fn needle_area_kind_and_rect_follow_snapshot_data() {
    let match_area = NeedleArea {
        kind: None,
        x: Some(100.0),
        y: Some(200.0),
        w: Some(200.0),
        h: Some(100.0),
        similarity: Some(98.0),
        result: Some("ok".to_string()),
    };
    assert_eq!(needle_area_kind(&match_area), NeedleAreaKind::Match);
    assert_eq!(
        needle_area_rect(&match_area, (1000, 500)),
        Some((0.1, 0.4, 0.2, 0.2))
    );
    let failed = NeedleArea {
        kind: None,
        result: Some("fail".to_string()),
        ..match_area.clone()
    };
    assert_eq!(needle_area_kind(&failed), NeedleAreaKind::Exclude);
    let exclude = NeedleArea {
        kind: Some("exclude".to_string()),
        result: Some("ok".to_string()),
        ..match_area.clone()
    };
    assert_eq!(needle_area_kind(&exclude), NeedleAreaKind::Exclude);
    let explicit_match = NeedleArea {
        kind: Some("match".to_string()),
        result: None,
        ..match_area.clone()
    };
    assert_eq!(needle_area_kind(&explicit_match), NeedleAreaKind::Match);
    let unknown_kind = NeedleArea {
        kind: Some("ocr".to_string()),
        result: Some("ok".to_string()),
        ..match_area.clone()
    };
    assert_eq!(needle_area_kind(&unknown_kind), NeedleAreaKind::Match);
    let clipped = NeedleArea {
        x: Some(900.0),
        y: Some(450.0),
        w: Some(500.0),
        h: Some(200.0),
        ..match_area.clone()
    };
    assert_eq!(
        needle_area_rect(&clipped, (1000, 500)),
        Some((0.9, 0.9, 0.1, 0.1))
    );
    let outside = NeedleArea {
        x: Some(2000.0),
        y: Some(0.0),
        w: Some(10.0),
        h: Some(10.0),
        ..match_area.clone()
    };
    assert_eq!(needle_area_rect(&outside, (1000, 500)), None);
    let zero = NeedleArea {
        w: Some(0.0),
        ..match_area.clone()
    };
    assert_eq!(needle_area_rect(&zero, (1000, 500)), None);
    let missing = NeedleArea {
        x: None,
        ..match_area
    };
    assert_eq!(needle_area_rect(&missing, (1000, 500)), None);
    assert_eq!(needle_area_rect(&missing, (0, 0)), None);
}

#[test]
fn areas_for_screenshot_returns_step_areas() {
    let mut snapshot = sample_snapshot();
    if let Some(detail) = snapshot
        .failing_modules
        .first_mut()
        .and_then(|module| module.details.first_mut())
    {
        detail.area = vec![NeedleArea {
            kind: None,
            x: Some(10.0),
            y: Some(20.0),
            w: Some(30.0),
            h: Some(40.0),
            similarity: Some(100.0),
            result: Some("ok".to_string()),
        }];
    }
    assert_eq!(areas_for_screenshot(&snapshot, 1).len(), 1);
    assert!(areas_for_screenshot(&snapshot, 0).is_empty());
    assert!(areas_for_screenshot(&snapshot, 99).is_empty());
}

#[test]
fn needle_follows_owning_step_per_screenshot() {
    let mut snapshot = sample_snapshot();
    if let Some(module) = snapshot.failing_modules.first_mut() {
        module.details = vec![
            ocr_core::StepDetail {
                screenshot_file: Some("screenshots/boot-1.png".to_string()),
                needle_image_file: Some("needles/a.png".to_string()),
                ..Default::default()
            },
            ocr_core::StepDetail {
                screenshot_file: Some("screenshots/boot-2.png".to_string()),
                needle_image_file: Some("needles/boot.png".to_string()),
                ..Default::default()
            },
        ];
    }
    assert_eq!(needle_for_screenshot(&snapshot, 0), Some(0));
    assert_eq!(needle_for_screenshot(&snapshot, 1), Some(1));
    if let Some(module) = snapshot.failing_modules.first_mut() {
        module.details[0].needle_image_file = None;
    }
    assert_eq!(needle_for_screenshot(&snapshot, 0), None);
    assert_eq!(needle_for_screenshot(&snapshot, 1), Some(1));
    assert_eq!(needle_for_screenshot(&snapshot, 9), Some(1));
}

#[test]
fn timeline_navigation_helpers_cover_passed_modules_and_log_window() {
    let mut snapshot = sample_snapshot();
    snapshot.screenshots = vec![
        "screenshots/pass.png".to_string(),
        "screenshots/fail.png".to_string(),
    ];
    snapshot.needle_images = vec!["needles/pass.png".to_string()];
    snapshot.timeline = vec![
        ocr_core::TimelineModule {
            name: "passed_module".to_string(),
            category: Some("test".to_string()),
            result: "passed".to_string(),
            steps: vec![ocr_core::StepDetail {
                num: Some(1),
                result: Some("ok".to_string()),
                screenshot_file: Some("screenshots/pass.png".to_string()),
                needle_image_file: Some("needles/pass.png".to_string()),
                area: vec![NeedleArea {
                    kind: None,
                    x: Some(10.0),
                    y: Some(20.0),
                    w: Some(30.0),
                    h: Some(40.0),
                    similarity: None,
                    result: None,
                }],
                ..Default::default()
            }],
            log_start_line: Some(4),
            log_end_line: Some(8),
        },
        ocr_core::TimelineModule {
            name: "failing_module".to_string(),
            category: None,
            result: "failed".to_string(),
            steps: vec![ocr_core::StepDetail {
                num: Some(2),
                result: Some("fail".to_string()),
                screenshot_file: Some("screenshots/fail.png".to_string()),
                ..Default::default()
            }],
            log_start_line: Some(20),
            log_end_line: Some(30),
        },
    ];
    let modules = timeline_modules(&snapshot);
    assert_eq!(modules.len(), 2);
    let steps = timeline_steps(&snapshot);
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].module_name, "passed_module");
    assert_eq!(steps[0].screenshot_index, Some(0));
    assert_eq!(steps[0].needle_index, Some(0));
    assert_eq!(steps[1].module_index, 1);
    assert_eq!(first_failed_step_index(&steps), 1);
    assert_eq!(areas_for_screenshot(&snapshot, 0).len(), 1);
    assert_eq!(needle_for_screenshot(&snapshot, 0), Some(0));
    let entries = step_entries(&snapshot);
    assert_eq!(entries.len(), 2);
    assert!(entries[0].contains("passed_module: #1 [ok]"));
    assert!(entries[1].contains("failing_module: #2 [fail]"));
    let heights = vec![10.0; 100];
    assert_eq!(log_scroll_for_line(&heights, 50), 500.0);
    let (start, end) = visible_log_lines(&heights, 500.0, 100.0, 1);
    assert_eq!(start, 49);
    assert_eq!(end, 61);
    assert_eq!(visible_log_lines(&[], 0.0, 100.0, 1), (0, 0));
}

#[test]
fn screenshot_and_steps_sizing_keeps_content_inside_panels() {
    let step_caption = "Step 32 of 381 · module 6 start_install #3 · 31 / 217";
    let caption = "start_install-3.png";
    for (width, height) in [(1280.0, 800.0), (1920.0, 1080.0), (1024.0, 720.0)] {
        let sizing = evidence_sizing(width, height);
        let inner_width = sizing.image_max_width + 4.0;
        let controls = evidence_controls_height(inner_width, step_caption, caption);
        let image_height = evidence_image_max_height(
            sizing.panel_height,
            inner_width,
            step_caption,
            caption,
            sizing.image_max_height,
        );
        assert!(image_height + controls + 26.0 <= sizing.panel_height + 0.01);
    }
    let wide = evidence_controls_height(900.0, "step", "shot.png");
    let narrow = evidence_controls_height(300.0, "step", "shot.png");
    assert!(narrow > wide);
    let longer = evidence_controls_height(300.0, &"long caption ".repeat(10), "shot.png");
    assert!(longer > narrow);
    let entries = vec![
        "first entry with some text".to_string(),
        "second entry with some text".to_string(),
        "third entry with some text".to_string(),
    ];
    assert_eq!(step_entries_scroll_offset(&entries, 0, 20, 15.0, 5.0), 0.0);
    assert!(step_entries_scroll_offset(&entries, 2, 20, 15.0, 5.0) > 40.0);
}
