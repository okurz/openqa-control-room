use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::comment::{JobComment, filter_comments_for_player, parse_published_judgment};
use crate::judgment::{EvidenceMark, Judgment};
use crate::taxonomy::{Cause, Evidence, Severity};

pub const POINTS_DECISIVE_CASE: u32 = 8;
pub const POINTS_EVIDENCE_MARK: u32 = 2;
pub const POINTS_PASSED_MODULE_EVIDENCE: u32 = 5;
pub const AGREEMENT_NOTE: &str = "Agreement means two distinct players recorded the same cause and evidence. It is not truth or a majority vote.";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobContext {
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub failing_modules: Vec<String>,
    #[serde(default)]
    pub modules: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreBreakdown {
    pub decisive_cases: u32,
    pub evidence_marks: u32,
    pub passed_module_evidence: u32,
    pub total: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AchievementId {
    FirstCase,
    PassedModuleEvidence,
    LogEvidence,
    ScreenshotEvidence,
    HonestInsufficient,
    ManyTestGroups,
    BlindAgreement,
    Published,
}

impl AchievementId {
    pub const ALL: [AchievementId; 8] = [
        AchievementId::FirstCase,
        AchievementId::PassedModuleEvidence,
        AchievementId::LogEvidence,
        AchievementId::ScreenshotEvidence,
        AchievementId::HonestInsufficient,
        AchievementId::ManyTestGroups,
        AchievementId::BlindAgreement,
        AchievementId::Published,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::FirstCase => "first_case",
            Self::PassedModuleEvidence => "passed_module_evidence",
            Self::LogEvidence => "log_evidence",
            Self::ScreenshotEvidence => "screenshot_evidence",
            Self::HonestInsufficient => "honest_insufficient",
            Self::ManyTestGroups => "many_test_groups",
            Self::BlindAgreement => "blind_agreement",
            Self::Published => "published",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::FirstCase => "First Case",
            Self::PassedModuleEvidence => "Smoking Gun",
            Self::LogEvidence => "Read the Tape",
            Self::ScreenshotEvidence => "Photo Evidence",
            Self::HonestInsufficient => "Honest Agent",
            Self::ManyTestGroups => "Wide Network",
            Self::BlindAgreement => "Double-O Blind Match",
            Self::Published => "Filed Report",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::FirstCase => "Record your first judgment.",
            Self::PassedModuleEvidence => {
                "Mark evidence in a passed module before the failing one."
            }
            Self::LogEvidence => "Use a log line range as evidence.",
            Self::ScreenshotEvidence => "Use a screenshot region as evidence.",
            Self::HonestInsufficient => "Record an honest insufficient-evidence judgment.",
            Self::ManyTestGroups => "Judge cases from at least three test groups.",
            Self::BlindAgreement => "Reach the same blind cause and evidence as another player.",
            Self::Published => "Publish a judgment as an openQA comment.",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Achievement {
    pub id: AchievementId,
    pub title: String,
    pub description: String,
    pub earned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressReport {
    pub score: ScoreBreakdown,
    pub personal_highscore: u32,
    pub cases: u32,
    pub rank: String,
    pub next_rank: Option<String>,
    pub points_to_next_rank: Option<u32>,
    pub achievements: Vec<Achievement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaderboardRow {
    pub player: String,
    pub score: u32,
    pub cases: u32,
    pub rank: String,
    pub achievements_earned: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerComparison {
    pub player: String,
    pub cause: Cause,
    pub evidence: Evidence,
    pub severity: Severity,
    pub agrees_with_viewer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobComparison {
    pub job_id: u64,
    pub viewer_cause: Cause,
    pub viewer_evidence: Evidence,
    pub entries: Vec<PlayerComparison>,
    pub agreement_note: String,
}

pub fn rank_title(score: u32) -> &'static str {
    if score >= 180 {
        "Chief of Intelligence"
    } else if score >= 120 {
        "Spymaster"
    } else if score >= 75 {
        "Station Chief"
    } else if score >= 45 {
        "Case Officer"
    } else if score >= 20 {
        "Field Courier"
    } else {
        "Rookie Agent"
    }
}

pub fn next_rank(score: u32) -> Option<(&'static str, u32)> {
    if score < 20 {
        Some(("Field Courier", 20 - score))
    } else if score < 45 {
        Some(("Case Officer", 45 - score))
    } else if score < 75 {
        Some(("Station Chief", 75 - score))
    } else if score < 120 {
        Some(("Spymaster", 120 - score))
    } else if score < 180 {
        Some(("Chief of Intelligence", 180 - score))
    } else {
        None
    }
}

pub fn module_name_from_screenshot(screenshot: &str) -> Option<String> {
    let file = screenshot.rsplit('/').next().unwrap_or(screenshot);
    let stem = file.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(file);
    if stem.is_empty() {
        return None;
    }
    if let Some((prefix, suffix)) = stem.rsplit_once('-')
        && !prefix.is_empty()
        && !suffix.is_empty()
        && suffix.chars().all(|character| character.is_ascii_digit())
    {
        return Some(prefix.to_string());
    }
    Some(stem.to_string())
}

fn mark_module(mark: &EvidenceMark) -> Option<String> {
    match mark {
        EvidenceMark::ScreenshotRegion {
            screenshot, module, ..
        } => module
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .map(ToString::to_string)
            .or_else(|| module_name_from_screenshot(screenshot)),
        EvidenceMark::LogLineRange { .. } => None,
    }
}

fn is_passed_module_evidence(mark: &EvidenceMark, context: Option<&JobContext>) -> bool {
    let Some(module) = mark_module(mark) else {
        return false;
    };
    let Some(context) = context else {
        return false;
    };
    if context
        .failing_modules
        .iter()
        .any(|failing| failing == &module)
    {
        return false;
    }
    let Some(last_failing_index) = context
        .modules
        .iter()
        .rposition(|name| context.failing_modules.contains(name))
    else {
        return false;
    };
    context
        .modules
        .iter()
        .position(|name| name == &module)
        .is_some_and(|index| index < last_failing_index)
}

fn case_points(judgment: &Judgment, context: Option<&JobContext>) -> (u32, u32, u32) {
    if judgment.evidence != Evidence::Decisive {
        return (0, 0, 0);
    }
    let mark = judgment
        .evidence_mark
        .as_ref()
        .map(|_| POINTS_EVIDENCE_MARK)
        .unwrap_or(0);
    let passed = judgment
        .evidence_mark
        .as_ref()
        .filter(|mark| is_passed_module_evidence(mark, context))
        .map(|_| POINTS_PASSED_MODULE_EVIDENCE)
        .unwrap_or(0);
    (POINTS_DECISIVE_CASE, mark, passed)
}

fn best_cases<'a>(
    judgments: &'a [Judgment],
    viewer: &str,
    contexts: &BTreeMap<u64, JobContext>,
) -> BTreeMap<u64, &'a Judgment> {
    let mut best: BTreeMap<u64, (u32, &'a Judgment)> = BTreeMap::new();
    for judgment in judgments
        .iter()
        .filter(|judgment| judgment.player == viewer)
    {
        let (decisive, mark, passed) = case_points(judgment, contexts.get(&judgment.job_id));
        let points = decisive + mark + passed;
        let replace = match best.get(&judgment.job_id) {
            Some((existing, _)) => points > *existing,
            None => true,
        };
        if replace {
            best.insert(judgment.job_id, (points, judgment));
        }
    }
    best.into_iter()
        .map(|(job_id, (_, judgment))| (job_id, judgment))
        .collect()
}

fn achievement_earned(
    id: AchievementId,
    judgments: &[Judgment],
    viewer_judgments: &[&Judgment],
    others: &[Judgment],
    viewer: &str,
    contexts: &BTreeMap<u64, JobContext>,
    published_jobs: &BTreeSet<u64>,
) -> bool {
    match id {
        AchievementId::FirstCase => !viewer_judgments.is_empty(),
        AchievementId::PassedModuleEvidence => viewer_judgments.iter().any(|judgment| {
            judgment.evidence == Evidence::Decisive
                && judgment.evidence_mark.as_ref().is_some_and(|mark| {
                    is_passed_module_evidence(mark, contexts.get(&judgment.job_id))
                })
        }),
        AchievementId::LogEvidence => viewer_judgments.iter().any(|judgment| {
            matches!(
                judgment.evidence_mark,
                Some(EvidenceMark::LogLineRange { .. })
            )
        }),
        AchievementId::ScreenshotEvidence => viewer_judgments.iter().any(|judgment| {
            matches!(
                judgment.evidence_mark,
                Some(EvidenceMark::ScreenshotRegion { .. })
            )
        }),
        AchievementId::HonestInsufficient => viewer_judgments
            .iter()
            .any(|judgment| judgment.evidence == Evidence::Insufficient),
        AchievementId::ManyTestGroups => {
            let groups: BTreeSet<&str> = viewer_judgments
                .iter()
                .map(|judgment| {
                    contexts
                        .get(&judgment.job_id)
                        .and_then(|context| context.group.as_deref())
                        .unwrap_or(judgment.test_name.as_str())
                })
                .collect();
            groups.len() >= 3
        }
        AchievementId::BlindAgreement => {
            let best = best_cases(judgments, viewer, contexts);
            best.values().any(|viewer_judgment| {
                judgments.iter().chain(others.iter()).any(|other| {
                    other.player != viewer
                        && other.job_id == viewer_judgment.job_id
                        && other.blind_cause == viewer_judgment.blind_cause
                        && other.evidence == viewer_judgment.evidence
                })
            })
        }
        AchievementId::Published => viewer_judgments
            .iter()
            .any(|judgment| published_jobs.contains(&judgment.job_id)),
    }
}

pub fn evaluate_progress(
    judgments: &[Judgment],
    others: &[Judgment],
    viewer: &str,
    contexts: &BTreeMap<u64, JobContext>,
    published_jobs: &BTreeSet<u64>,
) -> ProgressReport {
    let viewer_judgments: Vec<&Judgment> = judgments
        .iter()
        .filter(|judgment| judgment.player == viewer)
        .collect();
    let best = best_cases(judgments, viewer, contexts);
    let mut score = ScoreBreakdown::default();
    for judgment in best.values() {
        let (decisive, mark, passed) = case_points(judgment, contexts.get(&judgment.job_id));
        score.decisive_cases += decisive;
        score.evidence_marks += mark;
        score.passed_module_evidence += passed;
    }
    score.total = score.decisive_cases + score.evidence_marks + score.passed_module_evidence;
    let cases = best.len() as u32;
    let total = score.total;
    let next = next_rank(total);
    let achievements = AchievementId::ALL
        .into_iter()
        .map(|id| Achievement {
            id,
            title: id.title().to_string(),
            description: id.description().to_string(),
            earned: achievement_earned(
                id,
                judgments,
                &viewer_judgments,
                others,
                viewer,
                contexts,
                published_jobs,
            ),
        })
        .collect();
    ProgressReport {
        personal_highscore: total,
        score,
        cases,
        rank: rank_title(total).to_string(),
        next_rank: next.map(|(title, _)| title.to_string()),
        points_to_next_rank: next.map(|(_, points)| points),
        achievements,
    }
}

pub fn leaderboard(
    judgments: &[Judgment],
    contexts: &BTreeMap<u64, JobContext>,
    published_by_player: &BTreeMap<String, BTreeSet<u64>>,
) -> Vec<LeaderboardRow> {
    let players: BTreeSet<&str> = judgments
        .iter()
        .map(|judgment| judgment.player.as_str())
        .collect();
    let empty = BTreeSet::new();
    let mut rows: Vec<LeaderboardRow> = players
        .into_iter()
        .map(|player| {
            let published = published_by_player.get(player).unwrap_or(&empty);
            let report = evaluate_progress(judgments, judgments, player, contexts, published);
            LeaderboardRow {
                player: player.to_string(),
                score: report.personal_highscore,
                cases: report.cases,
                rank: report.rank,
                achievements_earned: report
                    .achievements
                    .iter()
                    .filter(|achievement| achievement.earned)
                    .count(),
            }
        })
        .collect();
    rows.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| right.cases.cmp(&left.cases))
            .then_with(|| left.player.cmp(&right.player))
    });
    rows
}

fn latest_judgments(judgments: &[Judgment]) -> BTreeMap<(String, u64), &Judgment> {
    let mut latest = BTreeMap::new();
    for judgment in judgments {
        latest.insert((judgment.player.clone(), judgment.job_id), judgment);
    }
    latest
}

pub fn compare_job(
    judgments: &[Judgment],
    viewer: &str,
    job_id: u64,
    viewer_has_judged: bool,
) -> Option<JobComparison> {
    if !viewer_has_judged {
        return None;
    }
    let latest = latest_judgments(judgments);
    let viewer_judgment = latest.get(&(viewer.to_string(), job_id))?;
    let mut entries: Vec<PlayerComparison> = latest
        .iter()
        .filter(|((player, job), _)| *job == job_id && player != viewer)
        .map(|((player, _), judgment)| PlayerComparison {
            player: player.clone(),
            cause: judgment.cause,
            evidence: judgment.evidence,
            severity: judgment.severity,
            agrees_with_viewer: judgment.cause == viewer_judgment.cause
                && judgment.evidence == viewer_judgment.evidence,
        })
        .collect();
    entries.sort_by(|left, right| left.player.cmp(&right.player));
    Some(JobComparison {
        job_id,
        viewer_cause: viewer_judgment.cause,
        viewer_evidence: viewer_judgment.evidence,
        entries,
        agreement_note: AGREEMENT_NOTE.to_string(),
    })
}

pub fn compare_jobs(judgments: &[Judgment], viewer: &str) -> Vec<JobComparison> {
    let judged: BTreeSet<u64> = judgments
        .iter()
        .filter(|judgment| judgment.player == viewer)
        .map(|judgment| judgment.job_id)
        .collect();
    judged
        .into_iter()
        .filter_map(|job_id| compare_job(judgments, viewer, job_id, true))
        .collect()
}

pub fn published_judgments_from_comments(
    job_id: u64,
    test_name: &str,
    comments: &[JobComment],
    viewer: &str,
    viewer_has_judged: bool,
) -> Vec<Judgment> {
    let filtered = filter_comments_for_player(comments, viewer, viewer_has_judged);
    filtered
        .visible
        .iter()
        .filter_map(|comment| {
            parse_published_judgment(&comment.text, job_id, test_name, &comment.user_name)
        })
        .collect()
}
