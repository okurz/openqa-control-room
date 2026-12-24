use super::*;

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

pub(super) fn confirm_post(config: &Config, state: &mut UiState) {
    if !config.persist {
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
    });
    state.post_in_flight = true;
    state.status = format!("Posting comment to {host}...");
    state.dirty = true;
}

pub fn apply_post_result(
    finished: PostFinished,
    config: &Config,
    state: &mut UiState,
) -> Option<CopyRequest> {
    state.post_in_flight = false;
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
            state.status = format!(
                "{} comment {id} on {}{save_note}",
                if updated { "Updated" } else { "Posted" },
                finished.host
            );
            None
        }
        PostResult::MissingCredentials => {
            state.status = format!(
                "No API credentials for {} in client.conf; copied comment and opened job page.",
                finished.host
            );
            Some(CopyRequest {
                text: finished.comment,
                url: finished.url,
            })
        }
        PostResult::Failed(message) => {
            state.status = format!("Posting failed: {message}");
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
    if let Some(judge) = judge_mut(state) {
        judge.rating.note_editing = false;
        judge.error = None;
        judge.complete = Some(CompleteState {
            judgment,
            comment,
            send_confirm: false,
        });
    }
    state.dirty = true;
}
