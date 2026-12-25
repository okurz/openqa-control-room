use super::*;

pub(super) fn build_rating_panel(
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
        .with_children(|panel| {
            spawn_label(panel, assets, "RATE THE INVESTIGATION", 14.5, TEXT_ACCENT);
            let llm_cause = judge
                .revealed
                .as_ref()
                .and_then(|llm| llm.classification)
                .map(|cause| cause.as_str())
                .unwrap_or("none");
            spawn_label(
                panel,
                assets,
                format!("CAUSE — LLM classification: {llm_cause}"),
                13.0,
                TEXT_ACCENT,
            );
            let matches = judge.session.cause_matches_llm();
            let blind = judge.session.blind_cause().unwrap_or(Cause::Test);
            let choices = cause_choices(matches, blind);
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        column_gap: px(6),
                        row_gap: px(5),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|row| {
                    for choice in choices {
                        let selected = judge.rating.cause.as_ref() == Some(&choice.rating());
                        spawn_button(
                            row,
                            assets,
                            choice.label(),
                            UiAction::ChooseCause(choice),
                            selected,
                        );
                    }
                });
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Row,
                        column_gap: px(12),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|row| {
                    row.spawn((
                        Node {
                            width: px(0),
                            flex_grow: 1.0,
                            flex_basis: px(0),
                            flex_direction: FlexDirection::Column,
                            row_gap: px(3),
                            min_width: px(0),
                            ..default()
                        },
                        Pickable::IGNORE,
                    ))
                    .with_children(|column| {
                        spawn_rating_row(
                            column,
                            assets,
                            "BISECT",
                            &[("Right", GateRating::Right), ("Wrong", GateRating::Wrong)],
                            judge.rating.bisect,
                            UiAction::SetBisect,
                        );
                    });
                    row.spawn((
                        Node {
                            width: px(0),
                            flex_grow: 1.0,
                            flex_basis: px(0),
                            flex_direction: FlexDirection::Column,
                            row_gap: px(3),
                            min_width: px(0),
                            ..default()
                        },
                        Pickable::IGNORE,
                    ))
                    .with_children(|column| {
                        spawn_rating_row(
                            column,
                            assets,
                            "RESTART",
                            &[("Right", GateRating::Right), ("Wrong", GateRating::Wrong)],
                            judge.rating.restart,
                            UiAction::SetRestart,
                        );
                    });
                });
            spawn_reason_row(panel, assets, judge);
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(8),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|row| {
                    spawn_label(row, assets, "NOTE (optional)", 13.0, TEXT_ACCENT);
                    spawn_button(
                        row,
                        assets,
                        "Edit note [N]",
                        UiAction::ToggleNote,
                        judge.rating.note_editing,
                    );
                });
            let note_text = if judge.rating.note.is_empty() {
                "(empty)".to_string()
            } else {
                judge.rating.note.clone()
            };
            let cursor = if judge.rating.note_editing { "_" } else { "" };
            spawn_wrapped(
                panel,
                assets,
                &format!("{note_text}{cursor}"),
                13.0,
                TEXT_MAIN,
                58,
            );
            if judge.rating.note_editing {
                spawn_label(
                    panel,
                    assets,
                    "Typing note: Enter finishes, Esc cancels editing.",
                    12.0,
                    TEXT_DIM,
                );
            }
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(10),
                        flex_shrink: 0.0,
                        margin: UiRect {
                            top: px(2),
                            ..default()
                        },
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|row| {
                    spawn_button(
                        row,
                        assets,
                        "Submit rating [Enter]",
                        UiAction::SubmitRating,
                        true,
                    );
                });
            spawn_error(panel, assets, judge);
        });
}

pub(super) fn spawn_rating_row(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    title: &str,
    options: &[(&str, GateRating)],
    current: Option<GateRating>,
    make_action: impl Fn(GateRating) -> UiAction,
) {
    spawn_label(parent, assets, title, 13.0, TEXT_ACCENT);
    parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(6),
                row_gap: px(5),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|row| {
            for (label, value) in options {
                spawn_button(
                    row,
                    assets,
                    *label,
                    make_action(*value),
                    current == Some(*value),
                );
            }
        });
}

pub(super) fn spawn_reason_row(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    judge: &JudgeState,
) {
    spawn_label(parent, assets, "REASONS AND SUMMARY", 13.0, TEXT_ACCENT);
    parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(6),
                row_gap: px(5),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|row| {
            for (label, value) in [
                ("Grounded", ReasonRating::Grounded),
                ("Missed the cause", ReasonRating::MissedCause),
                ("Made something up", ReasonRating::MadeUp),
            ] {
                spawn_button(
                    row,
                    assets,
                    label,
                    UiAction::SetReasons(value),
                    judge.rating.reasons == Some(value),
                );
            }
        });
}

pub(super) fn build_complete_panel(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    judge: &JudgeState,
    config: &Config,
) {
    let Some(complete) = &judge.complete else {
        return;
    };
    let defect = complete.judgment.product_defect();
    let (color, outcome) = match defect {
        ocr_core::ProductDefect::Yes => (Color::srgb(1.0, 0.35, 0.3), prompt_for_outcome(defect)),
        ocr_core::ProductDefect::No => (TEXT_GOOD, prompt_for_outcome(defect)),
        ocr_core::ProductDefect::Unproven => (TEXT_WARN, prompt_for_outcome(defect)),
    };
    parent
        .spawn((
            panel_node(Val::Auto, 0.0, FlexDirection::Column),
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            spawn_label(panel, assets, outcome, 22.0, color);
            spawn_wrapped(
                panel,
                assets,
                &format!(
                    "cause: {} · evidence: {} · product defect: {} · severity: {} · score +{}",
                    complete.judgment.cause.as_str(),
                    complete.judgment.evidence.as_str(),
                    defect.as_str(),
                    complete.judgment.severity.as_str(),
                    complete.judgment.score()
                ),
                14.0,
                TEXT_MAIN,
                78,
            );
            if let Some(note) = &complete.judgment.note {
                spawn_wrapped(panel, assets, &format!("note: {note}"), 13.0, TEXT_DIM, 78);
            }
        });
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
                "COMMENT FOR openQA (exact text)",
                15.0,
                TEXT_ACCENT,
            );
            panel
                .spawn((
                    ScrollPane(PaneKind::Comment),
                    Node {
                        width: percent(100),
                        flex_grow: 1.0,
                        min_height: px(0),
                        overflow: Overflow::scroll_y(),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    ScrollPosition::default(),
                ))
                .with_children(|scroll| {
                    scroll.spawn((
                        Text::new(wrap_text(&complete.comment, 74).join("\n")),
                        TextLayout::new(Justify::Left, LineBreak::NoWrap),
                        text_font(assets, 13.5),
                        TextColor(Color::srgb(0.9, 0.95, 1.0)),
                        Pickable::IGNORE,
                    ));
                });
        });
    let host = config
        .post_host
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let can_post = ensure_post_available(config);
    parent
        .spawn((
            panel_node(Val::Auto, 0.0, FlexDirection::Column),
            BackgroundColor(PANEL_BG),
            BorderColor::all(PANEL_BORDER),
        ))
        .with_children(|panel| {
            panel
                .spawn((
                    Node {
                        width: percent(100),
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        align_items: AlignItems::Center,
                        column_gap: px(8),
                        row_gap: px(6),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|row| {
                    spawn_button(
                        row,
                        assets,
                        "Copy to clipboard and open job page [C]",
                        UiAction::CopyAndOpen,
                        true,
                    );
                    for kind in report_actions_for_judgment(&complete.judgment) {
                        let (label, action) = match kind {
                            ReportActionKind::ProductBug => {
                                ("Report product bug [B]", UiAction::ReportProductBug)
                            }
                            ReportActionKind::TestIssue => {
                                ("Report test issue [T]", UiAction::ReportTestIssue)
                            }
                        };
                        spawn_button(row, assets, label, action, false);
                    }
                    if can_post {
                        if complete.send_confirm {
                            spawn_button(
                                row,
                                assets,
                                "Confirm post [Y]",
                                UiAction::ConfirmPost,
                                true,
                            );
                            spawn_button(row, assets, "Cancel [Esc]", UiAction::CancelPost, false);
                        } else {
                            spawn_button(
                                row,
                                assets,
                                format!("Post to {host} [P]"),
                                UiAction::RequestPost,
                                false,
                            );
                        }
                    }
                });
            if complete.send_confirm {
                spawn_wrapped(
                    panel,
                    assets,
                    &format!("Post this comment publicly as {} to {host}?", config.player),
                    13.0,
                    TEXT_WARN,
                    78,
                );
            } else if !can_post {
                let message = if !config.posting_allowed() {
                    "Posting disabled in demo, screenshot, record or benchmark mode."
                } else {
                    "Manual posting needs --post-host HOST; auto-post is offered after your first judgment or in the dossier [A]."
                };
                spawn_wrapped(panel, assets, message, 12.5, TEXT_DIM, 78);
            }
        });
}
