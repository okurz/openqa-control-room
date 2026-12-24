use super::*;

pub(super) fn spawn_error(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    judge: &JudgeState,
) {
    if let Some(error) = &judge.error {
        spawn_wrapped(parent, assets, error, 14.0, TEXT_WARN, 78);
    }
}

pub(super) fn build_judge(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    judge: &JudgeState,
    status: &str,
    config: &Config,
    sizing: EvidenceSizing,
) {
    let snapshot = &job.snapshot;
    let test_name = snapshot.test.as_deref().unwrap_or(&snapshot.name);
    parent
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                width: percent(100),
                height: percent(100),
                padding: px(12).all(),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(OVERLAY_BG),
            UiZoomRoot,
            UiTransform::IDENTITY,
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: percent(100),
                    height: px(40),
                    flex_shrink: 0.0,
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: px(12),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|header| {
                header
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(14),
                        ..default()
                    })
                    .with_children(|titles| {
                        spawn_label(
                            titles,
                            assets,
                            format!("JUDGE  #{}  {test_name}", snapshot.job_id),
                            22.0,
                            TEXT_ACCENT,
                        );
                        spawn_label(titles, assets, phase_name(judge), 15.0, TEXT_WARN);
                    });
                header
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(8),
                        ..default()
                    })
                    .with_children(|buttons| {
                        if judge.complete.is_none() {
                            spawn_button(buttons, assets, "Skip [S]", UiAction::Skip, false);
                        }
                        spawn_button(
                            buttons,
                            assets,
                            "Close [Esc]",
                            UiAction::CloseOverlay,
                            false,
                        );
                    });
            });

            root.spawn((
                Node {
                    width: percent(100),
                    height: px(0),
                    flex_grow: 1.0,
                    min_height: px(0),
                    flex_direction: FlexDirection::Row,
                    column_gap: px(10),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|body| {
                let drag_enabled = judge.complete.is_none()
                    && matches!(judge.session.phase(), Phase::MarkEvidence);
                build_evidence_left(
                    body,
                    assets,
                    job,
                    judge.screenshot,
                    judge.show_needle,
                    drag_enabled,
                    sizing,
                    judge.step,
                );

                body.spawn((
                    Node {
                        width: percent(48),
                        height: percent(100),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(8),
                        min_width: px(0),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|right| {
                    if judge.complete.is_some() {
                        build_complete_panel(right, assets, judge, config);
                    } else if judge.revealed.is_some()
                        && matches!(judge.session.phase(), Phase::Rating)
                    {
                        build_llm_panel(right, assets, judge);
                        build_rating_panel(right, assets, judge);
                    } else {
                        build_timeline_panel(right, assets, job, judge.module);
                        build_phase_card(right, assets, judge);
                        let clickable = matches!(judge.session.phase(), Phase::MarkEvidence);
                        build_judge_log_panel(right, assets, job, judge, clickable);
                    }
                });
            });

            if !status.is_empty() {
                spawn_label(root, assets, status, 13.0, TEXT_DIM);
            }
        });
}

pub(super) fn phase_name(judge: &JudgeState) -> String {
    if judge.complete.is_some() {
        return "JUDGMENT RECORDED".to_string();
    }
    match judge.session.phase() {
        Phase::Question { index } => format!("QUESTION {} / 3", index + 1),
        Phase::MarkEvidence => "MARK EVIDENCE".to_string(),
        Phase::MissingReason => "MISSING REASON".to_string(),
        Phase::Severity => "SEVERITY".to_string(),
        Phase::BlindComplete => "BLIND COMPLETE".to_string(),
        Phase::Rating => "RATE THE INVESTIGATION".to_string(),
        Phase::Complete => "JUDGMENT RECORDED".to_string(),
        Phase::Skipped => "SKIPPED".to_string(),
    }
}

pub(super) fn build_phase_card(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    judge: &JudgeState,
) {
    parent
        .spawn((
            panel_node(Val::Auto, 0.0, FlexDirection::Column),
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|card| {
            let phase = judge.session.phase().clone();
            match phase {
                Phase::Question { index } => {
                    if let Some(question) = judge.session.current_question() {
                        spawn_label(
                            card,
                            assets,
                            format!("QUESTION {} OF 3", index + 1),
                            15.0,
                            TEXT_ACCENT,
                        );
                        spawn_wrapped(card, assets, question.prompt, 19.0, TEXT_MAIN, 64);
                        spawn_wrapped(
                            card,
                            assets,
                            &format!("Definition: {}", question.definition),
                            13.0,
                            TEXT_DIM,
                            78,
                        );
                        spawn_wrapped(
                            card,
                            assets,
                            &format!("Example: {}", question.example),
                            12.5,
                            TEXT_DIM,
                            82,
                        );
                    }
                    card.spawn((
                        Node {
                            flex_direction: FlexDirection::Row,
                            flex_wrap: FlexWrap::Wrap,
                            column_gap: px(8),
                            row_gap: px(6),
                            margin: UiRect { top: px(6), ..default() },
                            ..default()
                        },
                        Pickable::IGNORE,
                    ))
                    .with_children(|row| {
                        spawn_button(
                            row,
                            assets,
                            "Yes [1/Y]",
                            UiAction::AnswerQuestion(true),
                            false,
                        );
                        spawn_button(
                            row,
                            assets,
                            "No [2/N]",
                            UiAction::AnswerQuestion(false),
                            false,
                        );
                        spawn_button(row, assets, "Skip [S]", UiAction::Skip, false);
                    });
                }
                Phase::MarkEvidence => {
                    spawn_label(card, assets, "MARK EVIDENCE FOR YOUR YES", 16.0, TEXT_ACCENT);
                    spawn_wrapped(
                        card,
                        assets,
                        "Click two log lines in the panel below, or drag a rectangle on the screenshot. Then confirm with Enter.",
                        14.0,
                        TEXT_MAIN,
                        78,
                    );
                    let pending = match &judge.pending_mark {
                        Some(EvidenceMark::LogLineRange {
                            file,
                            start_line,
                            end_line,
                        }) => format!(
                            "Selected: log lines {start_line}-{end_line} in {file}"
                        ),
                        Some(EvidenceMark::ScreenshotRegion {
                            screenshot,
                            x,
                            y,
                            width,
                            height,
                            module,
                            step,
                        }) => format!(
                            "Selected: {screenshot} region x={x} y={y} w={width} h={height} ({}, step {})",
                            module.as_deref().unwrap_or("?"),
                            step.map(|value| value.to_string())
                                .unwrap_or_else(|| "?".to_string())
                        ),
                        None => "No evidence selected yet.".to_string(),
                    };
                    spawn_wrapped(card, assets, &pending, 14.0, TEXT_ACCENT, 78);
                    card.spawn((
                        Node {
                            flex_direction: FlexDirection::Row,
                            flex_wrap: FlexWrap::Wrap,
                            column_gap: px(8),
                            row_gap: px(6),
                            margin: UiRect { top: px(6), ..default() },
                            ..default()
                        },
                        Pickable::IGNORE,
                    ))
                    .with_children(|row| {
                        spawn_button(
                            row,
                            assets,
                            "Confirm evidence [Enter]",
                            UiAction::ConfirmEvidence,
                            true,
                        );
                        spawn_button(
                            row,
                            assets,
                            "Clear [Backspace]",
                            UiAction::ClearEvidence,
                            false,
                        );
                    });
                }
                Phase::MissingReason => {
                    spawn_label(card, assets, "WHAT IS MISSING?", 16.0, TEXT_ACCENT);
                    spawn_wrapped(
                        card,
                        assets,
                        "None of the three causes can be shown. Evidence becomes insufficient and product defect unproven (NOT safe).",
                        14.0,
                        TEXT_MAIN,
                        78,
                    );
                    for (number, (reason, label)) in missing_reason_choices().into_iter().enumerate() {
                        spawn_button(
                            card,
                            assets,
                            format!("{}. {label}", number + 1),
                            UiAction::ChooseMissing(reason),
                            false,
                        );
                    }
                }
                Phase::Severity => {
                    spawn_label(card, assets, "SEVERITY", 16.0, TEXT_ACCENT);
                    spawn_wrapped(
                        card,
                        assets,
                        "How severe is the failure for the product or build?",
                        14.0,
                        TEXT_MAIN,
                        78,
                    );
                    for (number, (severity, label)) in severity_choices().into_iter().enumerate() {
                        spawn_button(
                            card,
                            assets,
                            format!("{}. {label}", number + 1),
                            UiAction::ChooseSeverity(severity),
                            false,
                        );
                    }
                }
                Phase::BlindComplete => {
                    spawn_label(card, assets, "BLIND PHASE COMPLETE", 16.0, TEXT_ACCENT);
                    let cause = judge
                        .session
                        .blind_cause()
                        .map(|cause| cause.as_str())
                        .unwrap_or("?");
                    let evidence = judge
                        .session
                        .evidence()
                        .map(|value| value.as_str())
                        .unwrap_or("?");
                    let severity = judge
                        .session
                        .severity()
                        .map(|value| value.as_str())
                        .unwrap_or("?");
                    let missing = judge
                        .session
                        .missing_reason()
                        .map(|value| value.as_str())
                        .unwrap_or("none");
                    spawn_wrapped(
                        card,
                        assets,
                        &format!(
                            "Your verdict: cause {cause} · evidence {evidence} · severity {severity} · missing reason {missing}"
                        ),
                        15.0,
                        TEXT_MAIN,
                        76,
                    );
                    spawn_wrapped(
                        card,
                        assets,
                        "The LLM investigation is still hidden. Reveal it to compare and rate it.",
                        13.0,
                        TEXT_DIM,
                        78,
                    );
                    spawn_button(
                        card,
                        assets,
                        "Reveal LLM investigation [R]",
                        UiAction::Reveal,
                        true,
                    );
                }
                Phase::Rating | Phase::Complete | Phase::Skipped => {
                    spawn_label(card, assets, "SESSION", 16.0, TEXT_ACCENT);
                }
            }
            spawn_error(card, assets, judge);
        });
}

pub(super) fn build_judge_log_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    job: &JobData,
    judge: &JudgeState,
    clickable: bool,
) {
    let range = match (judge.log_anchor, judge.log_focus) {
        (Some(anchor), Some(focus)) => Some((anchor.min(focus), anchor.max(focus))),
        _ => None,
    };
    build_log_panel_view(
        parent,
        assets,
        job,
        judge.log_source,
        range,
        clickable,
        judge.log_scroll,
        judge.log_jump_line,
    );
}

pub(super) fn build_llm_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    judge: &JudgeState,
) {
    parent
        .spawn((
            panel_node(Val::Px(0.0), 1.0, FlexDirection::Column),
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            spawn_label(
                panel,
                assets,
                "LLM INVESTIGATION (REVEALED)",
                15.0,
                TEXT_ACCENT,
            );
            panel
                .spawn((
                    ScrollPane(PaneKind::Reveal),
                    Node {
                        width: percent(100),
                        height: px(0),
                        flex_grow: 1.0,
                        min_height: px(0),
                        overflow: Overflow::scroll_y(),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    ScrollPosition::default(),
                ))
                .with_children(|scroll| {
                    if let Some(llm) = &judge.revealed {
                        scroll.spawn((
                            Text::new(reveal_text(llm, 74)),
                            TextLayout::new(Justify::Left, LineBreak::NoWrap),
                            text_font(assets, 12.5),
                            TextColor(Color::srgb(0.85, 0.9, 0.97)),
                            Pickable::IGNORE,
                        ));
                    } else {
                        spawn_label(scroll, assets, "No revealed comment", 14.0, TEXT_DIM);
                    }
                });
        });
}
