use super::*;
use ocr_core::{
    DEFAULT_POST_INTERVAL_SECONDS, EXAMPLE_POST_COMMENT, PostTransport, PostingTools,
    resolve_transport, unix_now,
};

pub(super) fn copy_and_open(config: &Config, state: &mut UiState) {
    let (job_id, text) = match &state.overlay {
        Overlay::Judge(judge) => {
            let Some(complete) = &judge.complete else {
                return;
            };
            (complete.judgment.job_id, complete.comment.clone())
        }
        _ => return,
    };
    let url = job_url(&config.host, job_id);
    state.pending_copy = Some(CopyRequest { text, url });
    state.status = "Copying comment to clipboard and opening job page...".to_string();
    state.dirty = true;
}

pub fn effective_auto_host(config: &Config, state: &UiState) -> Option<String> {
    if state.auto_post_session_off || !config.posting_allowed() {
        return None;
    }
    if let Some(host) = config
        .auto_post_host
        .as_deref()
        .map(str::trim)
        .filter(|host| !host.is_empty())
    {
        return Some(host.trim_end_matches('/').to_string());
    }
    state
        .posting_settings
        .effective_enabled_host()
        .map(|host| host.trim_end_matches('/').to_string())
}

pub fn effective_post_transport(config: &Config, state: &UiState) -> PostTransport {
    resolve_transport(
        config.transport.or(state.posting_settings.transport),
        &PostingTools::detect(),
    )
}

pub fn prompt_example_comment(config: &Config, state: &UiState) -> String {
    if let Some(Overlay::Judge(judge)) = state.post_settings_return.as_deref()
        && let Some(complete) = &judge.complete
    {
        return complete.comment.clone();
    }
    state
        .local_judgments
        .iter()
        .rev()
        .find(|judgment| judgment.player == config.player)
        .or_else(|| state.local_judgments.last())
        .map(render_judgment_comment)
        .unwrap_or_else(|| EXAMPLE_POST_COMMENT.to_string())
}

pub fn consent_host(config: &Config, state: &UiState) -> String {
    effective_auto_host(config, state)
        .or_else(|| {
            config
                .post_host
                .as_deref()
                .map(str::trim)
                .filter(|host| !host.is_empty())
                .map(|host| host.trim_end_matches('/').to_string())
        })
        .or_else(|| {
            state
                .posting_settings
                .host
                .as_deref()
                .map(str::trim)
                .filter(|host| !host.is_empty())
                .map(|host| host.trim_end_matches('/').to_string())
        })
        .unwrap_or_else(|| config.host.trim().trim_end_matches('/').to_string())
}

fn persist_posting_settings(config: &Config, state: &mut UiState) -> bool {
    if !config.persist {
        return true;
    }
    if !state.posting_settings_writable {
        state.status = "Posting settings file unreadable; not overwritten".to_string();
        return false;
    }
    if let Err(error) = state.posting_settings.save(&state.posting_settings_path) {
        state.status = format!("Could not save posting settings: {error}");
        return false;
    }
    true
}

pub fn persist_outbox(config: &Config, state: &mut UiState) -> bool {
    if !config.persist {
        return true;
    }
    if !state.outbox_writable {
        return false;
    }
    if let Err(error) = state.outbox.save(&state.outbox_path) {
        state.status = format!("Could not save posting outbox: {error}");
        return false;
    }
    true
}

pub(super) fn open_post_settings(config: &Config, state: &mut UiState) {
    if !config.posting_allowed() {
        state.status =
            "Auto-post is unavailable in demo, screenshot, record or benchmark mode.".to_string();
        state.dirty = true;
        return;
    }
    let previous = std::mem::take(&mut state.overlay);
    state.post_settings_return = Some(Box::new(previous));
    state.overlay = Overlay::PostSettings { prompt: false };
    state.dirty = true;
}

pub(super) fn close_post_settings(state: &mut UiState) {
    state.overlay = state
        .post_settings_return
        .take()
        .map(|overlay| *overlay)
        .unwrap_or(Overlay::None);
    state.dirty = true;
}

pub(super) fn enable_auto_post(config: &Config, state: &mut UiState) {
    if !config.posting_allowed() {
        state.status =
            "Auto-post is unavailable in demo, screenshot, record or benchmark mode.".to_string();
        state.dirty = true;
        return;
    }
    let prompt = matches!(state.overlay, Overlay::PostSettings { prompt: true });
    let queued_context = if prompt {
        match state.post_settings_return.as_deref() {
            Some(Overlay::Judge(judge)) => judge
                .complete
                .as_ref()
                .map(|complete| (complete.judgment.clone(), complete.comment.clone())),
            _ => None,
        }
    } else {
        None
    };
    let host = consent_host(config, state);
    state.auto_post_session_off = false;
    state.posting_settings.enable(&host, config.transport);
    if persist_posting_settings(config, state) {
        state.status = format!(
            "Auto-post enabled for {host}. Each completed judgment posts after submit; switch off in Auto-post settings [A]."
        );
    }
    if prompt {
        if let Some((judgment, comment)) = queued_context {
            let target_host = effective_auto_host(config, state).unwrap_or_else(|| host.clone());
            let already_queued =
                state
                    .outbox
                    .contains(&target_host, &judgment.player, judgment.job_id)
                    || state.pending_post.as_ref().is_some_and(|post| {
                        post.host.trim().trim_end_matches('/') == target_host
                            && post.player == judgment.player
                            && post.job_id == judgment.job_id
                    });
            if !already_queued {
                enqueue_auto_post(config, state, &judgment, &comment, unix_now());
            }
        }
        close_post_settings(state);
    }
    state.dirty = true;
}

pub(super) fn disable_auto_post(config: &Config, state: &mut UiState) {
    if matches!(state.overlay, Overlay::PostSettings { prompt: true }) {
        let host = consent_host(config, state);
        state.posting_settings.disable();
        state.posting_settings.record_prompt_answer(&host, false);
        if persist_posting_settings(config, state) {
            state.status = format!(
                "Auto-post off; won't ask again for {host}. Press A in the dossier to change later."
            );
        }
        close_post_settings(state);
        state.dirty = true;
        return;
    }
    let host = consent_host(config, state);
    state.auto_post_session_off = true;
    state.posting_settings.disable();
    state.posting_settings.record_prompt_answer(&host, false);
    if persist_posting_settings(config, state) {
        state.status = "Auto-post disabled; queued comments will not be sent.".to_string();
    }
    state.dirty = true;
}

pub(super) fn confirm_post(config: &Config, state: &mut UiState) {
    if !config.posting_allowed() {
        state.status = "Posting disabled in demo or screenshot mode.".to_string();
        state.dirty = true;
        return;
    }
    let Some(host) = config
        .post_host
        .as_deref()
        .map(str::trim)
        .filter(|host| !host.is_empty())
    else {
        state.status = "Posting disabled: start with --post-host HOST.".to_string();
        state.dirty = true;
        return;
    };
    if state.post_in_flight {
        state.status = "A posting request is already running.".to_string();
        state.dirty = true;
        return;
    }
    let (job_id, text, confirmed) = match &mut state.overlay {
        Overlay::Judge(judge) => {
            let Some(complete) = &mut judge.complete else {
                return;
            };
            let confirmed = complete.send_confirm;
            complete.send_confirm = false;
            (
                complete.judgment.job_id,
                complete.comment.clone(),
                confirmed,
            )
        }
        _ => return,
    };
    if !confirmed {
        state.status = "Posting requires explicit confirmation.".to_string();
        state.dirty = true;
        return;
    }
    let existing_id = state.comment_ids.get(host, &config.player, job_id);
    state.pending_post = Some(PostRequest {
        host: host.to_string(),
        job_id,
        player: config.player.clone(),
        text,
        existing_id,
        transport: effective_post_transport(config, state),
    });
    state.post_in_flight = true;
    state.status = format!("Posting comment to {host}...");
    state.dirty = true;
}

fn maybe_show_auto_post_prompt(config: &Config, state: &mut UiState) {
    if !config.posting_allowed() || !config.persist {
        return;
    }
    if config
        .auto_post_host
        .as_deref()
        .map(str::trim)
        .is_some_and(|host| !host.is_empty())
    {
        return;
    }
    if effective_auto_host(config, state).is_some() {
        return;
    }
    let host = consent_host(config, state);
    if host.trim().is_empty() || state.posting_settings.prompt_answered(&host) {
        return;
    }
    let previous = std::mem::take(&mut state.overlay);
    state.post_settings_return = Some(Box::new(previous));
    state.overlay = Overlay::PostSettings { prompt: true };
    state.dirty = true;
}

fn enqueue_auto_post(
    config: &Config,
    state: &mut UiState,
    judgment: &Judgment,
    comment: &str,
    now: u64,
) {
    let Some(host) = effective_auto_host(config, state) else {
        return;
    };
    let existing_id = state
        .comment_ids
        .get(&host, &judgment.player, judgment.job_id);
    state.outbox.enqueue(
        &host,
        &judgment.player,
        judgment.job_id,
        comment,
        existing_id,
        now,
    );
    let saved = persist_outbox(config, state);
    queue_next_auto_post(config, state, now);
    if saved && !state.status.starts_with("Could not save posting outbox") {
        state.status = format!("Auto-post queued for job #{} to {host}.", judgment.job_id);
    }
    state.dirty = true;
}

pub fn queue_next_auto_post(config: &Config, state: &mut UiState, now: u64) -> bool {
    if state.post_in_flight || state.pending_post.is_some() {
        return false;
    }
    let Some(host) = effective_auto_host(config, state) else {
        return false;
    };
    let Some(entry) = state
        .outbox
        .due(&host, now, DEFAULT_POST_INTERVAL_SECONDS)
        .cloned()
    else {
        return false;
    };
    let existing_id = state
        .comment_ids
        .get(&entry.host, &entry.player, entry.job_id)
        .or(entry.existing_id);
    state.outbox.mark_dispatched(now);
    let saved = persist_outbox(config, state);
    state.pending_post = Some(PostRequest {
        host: entry.host.clone(),
        job_id: entry.job_id,
        player: entry.player.clone(),
        text: entry.text.clone(),
        existing_id,
        transport: effective_post_transport(config, state),
    });
    state.post_in_flight = true;
    if saved && !state.status.starts_with("Auto-post queued") {
        state.status = format!(
            "Auto-post queued for job #{} to {}.",
            entry.job_id, entry.host
        );
    }
    state.dirty = true;
    true
}

pub fn apply_post_result(
    finished: PostFinished,
    config: &Config,
    state: &mut UiState,
) -> Option<CopyRequest> {
    state.post_in_flight = false;
    let was_auto = state
        .outbox
        .contains(&finished.host, &finished.player, finished.job_id);
    match finished.result {
        PostResult::Posted { id, updated } => {
            state
                .comment_ids
                .set(&finished.host, &finished.player, finished.job_id, id);
            state.published_jobs.insert(finished.job_id);
            update_progression(config, state, true);
            let mut save_note = String::new();
            if config.persist {
                if state.comment_ids_writable {
                    let path = comments_sidecar_path(&config.judgments_path);
                    if let Err(error) = state.comment_ids.save(&path) {
                        save_note = format!(" (could not save comment id: {error})");
                    }
                } else {
                    save_note = " (comment id sidecar unreadable; not overwritten)".to_string();
                }
            }
            if was_auto {
                state
                    .outbox
                    .remove(&finished.host, &finished.player, finished.job_id);
                let outbox_saved = persist_outbox(config, state);
                let outbox_note = if outbox_saved {
                    String::new()
                } else {
                    " (could not save posting outbox)".to_string()
                };
                state.status = format!(
                    "Auto-post posted comment {id} on {} for job #{} ({}).{save_note}{outbox_note} Undo: edit or delete it on the job page; press C to copy the comment and open the page.",
                    finished.host,
                    finished.job_id,
                    if updated { "updated existing" } else { "new" }
                );
            } else {
                state.status = format!(
                    "{} comment {id} on {}{save_note}",
                    if updated { "Updated" } else { "Posted" },
                    finished.host
                );
            }
            None
        }
        PostResult::MissingCredentials => {
            if was_auto {
                state
                    .outbox
                    .remove(&finished.host, &finished.player, finished.job_id);
                let _ = persist_outbox(config, state);
                state.status = format!(
                    "Auto-post failed: no API credentials for {}; copied comment and opened job page.",
                    finished.host
                );
            } else {
                state.status = format!(
                    "No API credentials for {} in client.conf; copied comment and opened job page.",
                    finished.host
                );
            }
            Some(CopyRequest {
                text: finished.comment,
                url: finished.url,
            })
        }
        PostResult::Failed(message) => {
            if was_auto {
                let now = unix_now();
                let entry = state.outbox.record_failure(
                    &finished.host,
                    &finished.player,
                    finished.job_id,
                    &message,
                    now,
                );
                let saved = persist_outbox(config, state);
                if let Some(entry) = entry {
                    let delay = entry.next_attempt_at.saturating_sub(now);
                    state.status = format!(
                        "Auto-post failed: {message} (attempt {}, retrying in {delay}s). Press C to copy the comment and open the job page.",
                        entry.attempts
                    );
                } else {
                    state.status = format!("Auto-post failed: {message}");
                }
                if !saved {
                    state.status.push_str(" (could not save posting outbox)");
                }
            } else {
                state.status = format!("Posting failed: {message}");
            }
            None
        }
    }
}

pub(super) fn submit_rating(config: &Config, state: &mut UiState) {
    let (job, rating) = match &state.overlay {
        Overlay::Judge(judge) if judge.complete.is_none() => (judge.job, judge.rating.to_rating()),
        _ => return,
    };
    let Some(rating) = rating else {
        if let Some(judge) = judge_mut(state) {
            judge.error =
                Some("Select cause, BISECT, Restart and reasons before submitting.".to_string());
        }
        state.dirty = true;
        return;
    };
    let result: Result<Judgment, String> = {
        let Some(judge) = judge_mut(state) else {
            return;
        };
        judge
            .session
            .rate(rating)
            .map_err(|error| error.to_string())
    };
    let judgment = match result {
        Ok(judgment) => judgment,
        Err(error) => {
            if let Some(judge) = judge_mut(state) {
                judge.error = Some(error);
            }
            state.dirty = true;
            return;
        }
    };
    if config.persist
        && let Err(error) = append_judgment(&config.judgments_path, &judgment)
    {
        state.status = format!("Could not save judgment: {error}");
    }
    if let Some(slot) = state.outcomes.get_mut(job) {
        let previous = *slot;
        let next = outcome_from_judgment(&judgment);
        *slot = next;
        if previous == MachineOutcome::Fire {
            state.cases_left = state.cases_left.saturating_sub(1);
        }
        if previous != next {
            match next {
                MachineOutcome::Alarm => state.pending_sounds.push(SoundEffect::Alarm),
                MachineOutcome::Safe => state.pending_sounds.push(SoundEffect::FireOut),
                MachineOutcome::Smoke => state.pending_sounds.push(SoundEffect::Smoke),
                MachineOutcome::Fire => {}
            }
        }
    }
    state.progress.remove(&config.player, judgment.job_id);
    persist_progress(config, state);
    state.local_judgments.push(judgment.clone());
    update_progression(config, state, true);
    let comment = render_judgment_comment(&judgment);
    if effective_auto_host(config, state).is_some() {
        enqueue_auto_post(config, state, &judgment, &comment, unix_now());
    }
    if let Some(judge) = judge_mut(state) {
        judge.rating.note_editing = false;
        judge.error = None;
        judge.complete = Some(CompleteState {
            judgment,
            comment,
            send_confirm: false,
        });
    }
    maybe_show_auto_post_prompt(config, state);
    state.dirty = true;
}
