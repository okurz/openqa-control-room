use super::*;
use ocr_core::{
    ReportActionKind, product_bug_report_url, report_actions_for_judgment, test_issue_report_url,
};

pub fn report_module_step(job: &JobData, judge: &JudgeState) -> (String, u64) {
    if let Some(entry) = job.timeline.get(judge.step) {
        let step = entry
            .detail
            .num
            .unwrap_or((entry.step_index + 1) as u64)
            .max(1);
        return (entry.module_name.clone(), step);
    }
    if let Some(module) = timeline_modules(&job.snapshot).get(judge.module) {
        let step = module
            .steps
            .first()
            .and_then(|detail| detail.num)
            .unwrap_or(1)
            .max(1);
        return (module.name.clone(), step);
    }
    if let Some(module) = job.snapshot.failing_modules.first() {
        let step = module
            .details
            .first()
            .and_then(|detail| detail.num)
            .unwrap_or(1)
            .max(1);
        return (module.name.clone(), step);
    }
    (
        job.snapshot
            .test
            .clone()
            .unwrap_or_else(|| job.snapshot.name.clone()),
        1,
    )
}

pub fn report_url(
    kind: ReportActionKind,
    host: &str,
    job: &JobData,
    judge: &JudgeState,
) -> Option<String> {
    let complete = judge.complete.as_ref()?;
    if !report_actions_for_judgment(&complete.judgment).contains(&kind) {
        return None;
    }
    let (module, step) = report_module_step(job, judge);
    match kind {
        ReportActionKind::ProductBug => {
            product_bug_report_url(host, &job.snapshot, &complete.judgment, &module, step)
        }
        ReportActionKind::TestIssue => {
            test_issue_report_url(host, &job.snapshot, &complete.judgment, &module, step)
        }
    }
}

pub(super) fn open_report(
    kind: ReportActionKind,
    jobs: &Jobs,
    config: &Config,
    state: &mut UiState,
    tasks: &TaskQueue,
) {
    let Overlay::Judge(judge) = &state.overlay else {
        return;
    };
    let Some(complete) = &judge.complete else {
        return;
    };
    if !report_actions_for_judgment(&complete.judgment).contains(&kind) {
        state.status = format!("{} is not available for this verdict.", kind.label());
        state.dirty = true;
        return;
    }
    let Some(job) = jobs.get(judge.job) else {
        state.status = "Job data unavailable for report link.".to_string();
        state.dirty = true;
        return;
    };
    match report_url(kind, &config.host, job, judge) {
        Some(url) => {
            tasks.open_url(url);
            state.status = format!(
                "Opening {} in the browser (review and submit there; nothing was posted).",
                kind.label().to_lowercase()
            );
        }
        None => {
            state.status = format!("{} unavailable: no openQA host configured.", kind.label());
        }
    }
    state.dirty = true;
}
