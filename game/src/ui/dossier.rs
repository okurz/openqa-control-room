use super::*;
use ocr_core::AGREEMENT_NOTE;

pub(super) fn build_dossier(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    config: &Config,
    state: &UiState,
) {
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
                    column_gap: px(10),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|header| {
                spawn_label(
                    header,
                    assets,
                    format!("DOSSIER — {}", config.player),
                    22.0,
                    TEXT_ACCENT,
                );
                header
                    .spawn((
                        Node {
                            flex_direction: FlexDirection::Row,
                            flex_wrap: FlexWrap::Wrap,
                            align_items: AlignItems::Center,
                            column_gap: px(6),
                            row_gap: px(4),
                            ..default()
                        },
                        Pickable::IGNORE,
                    ))
                    .with_children(|buttons| {
                        spawn_chip(
                            buttons,
                            assets,
                            if state.audio_settings.muted {
                                "Unmute [M]"
                            } else {
                                "Mute [M]"
                            },
                            UiAction::ToggleMute,
                            state.audio_settings.muted,
                        );
                        spawn_chip(
                            buttons,
                            assets,
                            "Music - [,]",
                            UiAction::AdjustMusic(-0.1),
                            false,
                        );
                        spawn_chip(
                            buttons,
                            assets,
                            "Music + [.]",
                            UiAction::AdjustMusic(0.1),
                            false,
                        );
                        spawn_chip(
                            buttons,
                            assets,
                            "Effects - [-]",
                            UiAction::AdjustEffects(-0.1),
                            false,
                        );
                        spawn_chip(
                            buttons,
                            assets,
                            "Effects + [=]",
                            UiAction::AdjustEffects(0.1),
                            false,
                        );
                        spawn_chip(
                            buttons,
                            assets,
                            if state.comments_refresh_in_flight {
                                "Refreshing..."
                            } else {
                                "Refresh comments [R]"
                            },
                            UiAction::RefreshComments,
                            state.comments_refresh_in_flight,
                        );
                        let auto_post_on = effective_auto_host(config, state).is_some();
                        spawn_chip(
                            buttons,
                            assets,
                            if auto_post_on {
                                "Auto-post: on [A]"
                            } else {
                                "Auto-post: off [A]"
                            },
                            UiAction::OpenPostSettings,
                            auto_post_on,
                        );
                        spawn_chip(
                            buttons,
                            assets,
                            "Close [Tab]",
                            UiAction::CloseOverlay,
                            false,
                        );
                    });
            });
            if !state.status.is_empty() {
                spawn_label(root, assets, &state.status, 12.0, TEXT_DIM);
            }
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
                body.spawn((
                    Node {
                        width: percent(43),
                        height: percent(100),
                        flex_direction: FlexDirection::Column,
                        padding: px(8).all(),
                        border: px(1).all(),
                        border_radius: BorderRadius::all(px(5)),
                        row_gap: px(4),
                        min_width: px(0),
                        ..default()
                    },
                    BackgroundColor(PANEL_BG),
                    BorderColor::all(PANEL_BORDER),
                    Pickable::IGNORE,
                ))
                .with_children(|left| {
                    spawn_label(left, assets, "AGENT RECORD", 15.0, TEXT_ACCENT);
                    spawn_label(
                        left,
                        assets,
                        format!("Personal highscore: {}", state.progression.personal_highscore),
                        17.0,
                        TEXT_MAIN,
                    );
                    spawn_label(
                        left,
                        assets,
                        format!(
                            "Rank: {} · Cases: {}",
                            state.progression.rank, state.progression.cases
                        ),
                        14.0,
                        TEXT_GOOD,
                    );
                    let next_line = match (
                        &state.progression.next_rank,
                        state.progression.points_to_next_rank,
                    ) {
                        (Some(next), Some(points)) => {
                            format!("Next rank: {next} ({points} points)")
                        }
                        _ => "Top rank reached".to_string(),
                    };
                    spawn_label(left, assets, next_line, 12.0, TEXT_DIM);
                    spawn_label(
                        left,
                        assets,
                        format!(
                            "Score: decisive cases {} · evidence marks {} · passed module {}",
                            state.progression.score.decisive_cases,
                            state.progression.score.evidence_marks,
                            state.progression.score.passed_module_evidence
                        ),
                        12.0,
                        TEXT_DIM,
                    );
                    spawn_label(
                        left,
                        assets,
                        "No bonus for speed or agreeing with the LLM; insufficient and skips give zero.",
                        11.0,
                        TEXT_DIM,
                    );
                    spawn_label(left, assets, "ACHIEVEMENTS", 14.0, TEXT_ACCENT);
                    left.spawn((
                        ScrollPane(PaneKind::DossierLeft),
                        Node {
                            width: percent(100),
                            height: px(0),
                            flex_grow: 1.0,
                            min_height: px(0),
                            overflow: Overflow::scroll_y(),
                            flex_direction: FlexDirection::Column,
                            row_gap: px(4),
                            ..default()
                        },
                        ScrollPosition::default(),
                    ))
                    .with_children(|scroll| {
                        for achievement in &state.progression.achievements {
                            let marker = if achievement.earned { "[x]" } else { "[ ]" };
                            spawn_label(
                                scroll,
                                assets,
                                format!("{marker} {}", achievement.title),
                                13.0,
                                if achievement.earned {
                                    TEXT_GOOD
                                } else {
                                    TEXT_DIM
                                },
                            );
                            spawn_label(
                                scroll,
                                assets,
                                format!("    {}", achievement.description),
                                11.0,
                                TEXT_DIM,
                            );
                        }
                    });
                });
                body.spawn((
                    Node {
                        width: percent(57),
                        height: percent(100),
                        flex_direction: FlexDirection::Column,
                        padding: px(8).all(),
                        border: px(1).all(),
                        border_radius: BorderRadius::all(px(5)),
                        min_width: px(0),
                        ..default()
                    },
                    BackgroundColor(PANEL_BG),
                    BorderColor::all(PANEL_BORDER),
                    Pickable::IGNORE,
                ))
                .with_children(|right| {
                    right
                        .spawn((
                            ScrollPane(PaneKind::DossierRight),
                            Node {
                                width: percent(100),
                                height: px(0),
                                flex_grow: 1.0,
                                min_height: px(0),
                                overflow: Overflow::scroll_y(),
                                flex_direction: FlexDirection::Column,
                                row_gap: px(5),
                                ..default()
                            },
                            ScrollPosition::default(),
                        ))
                        .with_children(|scroll| {
                            spawn_label(
                                scroll,
                                assets,
                                format!(
                                    "AUDIO: music {}% · effects {}% · {}",
                                    (state.audio_settings.music_volume * 100.0).round(),
                                    (state.audio_settings.effects_volume * 100.0).round(),
                                    if state.audio_settings.muted {
                                        "muted"
                                    } else {
                                        "on"
                                    }
                                ),
                                12.0,
                                TEXT_DIM,
                            );
                            spawn_label(
                                scroll,
                                assets,
                                "LEADERBOARD (local, imported and published players)",
                                14.0,
                                TEXT_ACCENT,
                            );
                            if config.record_mode() {
                                spawn_label(
                                    scroll,
                                    assets,
                                    "Other players are demo data for this trailer.",
                                    11.5,
                                    TEXT_DIM,
                                );
                            }
                            if state.leaderboard.is_empty() {
                                spawn_label(scroll, assets, "No judgments recorded yet.", 12.0, TEXT_DIM);
                            }
                            for (index, row) in state.leaderboard.iter().enumerate() {
                                let player = if config.record_mode() && row.player != config.player {
                                    format!("{} (demo data)", row.player)
                                } else {
                                    row.player.clone()
                                };
                                spawn_label(
                                    scroll,
                                    assets,
                                    format!(
                                        "{}. {} — {} pts · {} cases · {} · {} achievements",
                                        index + 1,
                                        player,
                                        row.score,
                                        row.cases,
                                        row.rank,
                                        row.achievements_earned
                                    ),
                                    13.0,
                                    if row.player == config.player {
                                        TEXT_GOOD
                                    } else {
                                        TEXT_MAIN
                                    },
                                );
                            }
                            spawn_label(
                                scroll,
                                assets,
                                "COMPARISON (only jobs you have judged)",
                                14.0,
                                TEXT_ACCENT,
                            );
                            if state.comparisons.is_empty() {
                                spawn_label(scroll, assets, "No judged jobs yet.", 12.0, TEXT_DIM);
                            }
                            for comparison in &state.comparisons {
                                spawn_label(
                                    scroll,
                                    assets,
                                    format!(
                                        "Job #{} — you: {} / {}",
                                        comparison.job_id,
                                        comparison.viewer_cause.as_str(),
                                        comparison.viewer_evidence.as_str()
                                    ),
                                    13.0,
                                    TEXT_MAIN,
                                );
                                if comparison.entries.is_empty() {
                                    spawn_label(
                                        scroll,
                                        assets,
                                        "  No other players' judgments available. Import files or refresh comments.",
                                        11.0,
                                        TEXT_DIM,
                                    );
                                }
                                for entry in &comparison.entries {
                                    let player =
                                        if config.record_mode() && entry.player != config.player {
                                            format!("{} (demo data)", entry.player)
                                        } else {
                                            entry.player.clone()
                                        };
                                    spawn_label(
                                        scroll,
                                        assets,
                                        format!(
                                            "  {}: {} / {} / {} — {}",
                                            player,
                                            entry.cause.as_str(),
                                            entry.evidence.as_str(),
                                            entry.severity.as_str(),
                                            if entry.agrees_with_viewer {
                                                "agrees with you"
                                            } else {
                                                "differs from you"
                                            }
                                        ),
                                        12.0,
                                        if entry.agrees_with_viewer {
                                            TEXT_GOOD
                                        } else {
                                            TEXT_WARN
                                        },
                                    );
                                }
                            }
                            spawn_label(scroll, assets, AGREEMENT_NOTE, 11.0, TEXT_DIM);
                        });
                });
            });
        });
}
