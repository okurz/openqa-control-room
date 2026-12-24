use super::*;
use ocr_core::{
    EXAMPLE_POST_COMMENT, credential_source_for_host, default_client_conf_path,
    render_judgment_comment,
};

pub(super) fn build_post_settings(
    parent: &mut ChildSpawnerCommands,
    assets: &UiAssets,
    config: &Config,
    state: &UiState,
) {
    let host = consent_host(config, state);
    let enabled = effective_auto_host(config, state).is_some();
    let transport = effective_post_transport(config, state);
    let source = credential_source_for_host(&host, &default_client_conf_path());
    let example = state
        .local_judgments
        .iter()
        .rev()
        .find(|judgment| judgment.player == config.player)
        .or_else(|| state.local_judgments.last())
        .map(render_judgment_comment)
        .unwrap_or_else(|| EXAMPLE_POST_COMMENT.to_string());
    parent
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                width: percent(100),
                height: percent(100),
                padding: px(16).all(),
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
                    format!(
                        "AUTO-POST SETTINGS — {} is {}",
                        config.player,
                        if enabled { "ON" } else { "OFF" }
                    ),
                    22.0,
                    if enabled { TEXT_GOOD } else { TEXT_ACCENT },
                );
                header
                    .spawn((
                        Node {
                            flex_direction: FlexDirection::Row,
                            flex_wrap: FlexWrap::Wrap,
                            align_items: AlignItems::Center,
                            column_gap: px(8),
                            row_gap: px(4),
                            ..default()
                        },
                        Pickable::IGNORE,
                    ))
                    .with_children(|buttons| {
                        if enabled {
                            spawn_button(
                                buttons,
                                assets,
                                "Disable auto-post [D]",
                                UiAction::DisableAutoPost,
                                true,
                            );
                        } else {
                            spawn_button(
                                buttons,
                                assets,
                                "Consent and enable auto-post [Y]",
                                UiAction::EnableAutoPost,
                                true,
                            );
                        }
                        spawn_button(buttons, assets, "Close [Esc]", UiAction::CloseOverlay, false);
                    });
            });
            if !state.status.is_empty() {
                spawn_label(root, assets, &state.status, 12.0, TEXT_DIM);
            }
            spawn_wrapped(
                root,
                assets,
                &format!("Host: {host}"),
                15.0,
                TEXT_MAIN,
                90,
            );
            spawn_wrapped(
                root,
                assets,
                &format!("Account / key source: {}", source.describe()),
                14.0,
                TEXT_MAIN,
                90,
            );
            spawn_wrapped(
                root,
                assets,
                &format!(
                    "Transport: {transport} ({}). The openQA web UI only offers API keys to operators. Without a key the game copies the comment to the clipboard and opens the job page instead of posting.",
                    if config.transport.is_some() {
                        "from --transport"
                    } else if state.posting_settings.transport.is_some() {
                        "saved setting"
                    } else {
                        "auto"
                    }
                ),
                13.0,
                TEXT_DIM,
                90,
            );
            spawn_wrapped(
                root,
                assets,
                if enabled {
                    "Auto-post is ON. Every completed judgment posts immediately after submit without another dialog. Switch it off here at any time; queued comments stop sending."
                } else {
                    "Auto-post is OFF. Enabling is consent: after each completed judgment, the exact comment text below is posted automatically without another dialog. You can switch it off at any time in this screen."
                },
                14.0,
                if enabled { TEXT_GOOD } else { TEXT_WARN },
                90,
            );
            spawn_wrapped(
                root,
                assets,
                "What is sent: one comment per player and job, updated in place on later ratings. Snapshots, logs, screenshots and local files are never uploaded. Undo: edit or delete a posted comment on the openQA job page; the game remembers its comment id and updates instead of duplicating. Skipped, demo, screenshot, record and benchmark runs never post.",
                12.5,
                TEXT_DIM,
                90,
            );
            spawn_label(root, assets, "EXAMPLE COMMENT (exact text)", 14.0, TEXT_ACCENT);
            root.spawn((
                ScrollPane(PaneKind::DossierRight),
                Node {
                    width: percent(100),
                    height: px(0),
                    flex_grow: 1.0,
                    min_height: px(0),
                    overflow: Overflow::scroll_y(),
                    padding: px(8).all(),
                    border: px(1).all(),
                    border_radius: BorderRadius::all(px(5)),
                    flex_direction: FlexDirection::Column,
                    ..default()
                },
                BackgroundColor(PANEL_BG),
                BorderColor::all(PANEL_BORDER),
                ScrollPosition::default(),
            ))
            .with_children(|scroll| {
                scroll.spawn((
                    Text::new(wrap_text(&example, 86).join("\n")),
                    TextLayout::new(Justify::Left, bevy::text::LineBreak::NoWrap),
                    text_font(assets, 13.0),
                    TextColor(Color::srgb(0.9, 0.95, 1.0)),
                    Pickable::IGNORE,
                ));
            });
        });
}
