use std::collections::{BTreeMap, BTreeSet};

use ocr_core::progression::{
    AGREEMENT_NOTE, AchievementId, JobContext, POINTS_DECISIVE_CASE, POINTS_EVIDENCE_MARK,
    POINTS_PASSED_MODULE_EVIDENCE, compare_job, compare_jobs, evaluate_progress, leaderboard,
    module_name_from_screenshot, next_rank, published_judgments_from_comments, rank_title,
};
use ocr_core::{
    Cause, CauseRating, Evidence, EvidenceMark, GateRating, JobComment, Judgment, ReasonRating,
    Severity,
};

fn judgment(
    job_id: u64,
    player: &str,
    cause: Cause,
    evidence: Evidence,
    mark: Option<EvidenceMark>,
) -> Judgment {
    Judgment {
        job_id,
        test_name: format!("test-{job_id}"),
        player: player.to_string(),
        definitions_version: "1".to_string(),
        blind_cause: cause,
        cause,
        evidence,
        evidence_mark: mark,
        missing_reason: None,
        severity: Severity::NonCritical,
        cause_rating: CauseRating::Agree,
        bisect: GateRating::Right,
        restart: GateRating::Wrong,
        reasons: ReasonRating::Grounded,
        note: None,
    }
}

fn screenshot(name: &str, module: Option<&str>) -> EvidenceMark {
    EvidenceMark::ScreenshotRegion {
        screenshot: name.to_string(),
        x: 1,
        y: 1,
        width: 10,
        height: 10,
        module: module.map(ToString::to_string),
        step: Some(1),
    }
}

fn log_mark() -> EvidenceMark {
    EvidenceMark::LogLineRange {
        file: "autoinst-log.txt".to_string(),
        start_line: 1,
        end_line: 2,
    }
}

fn context(group: &str, modules: &[&str], failing: &[&str]) -> JobContext {
    JobContext {
        group: Some(group.to_string()),
        failing_modules: failing.iter().map(|name| name.to_string()).collect(),
        modules: modules.iter().map(|name| name.to_string()).collect(),
    }
}

#[test]
fn ranks_cover_every_threshold() {
    let cases = [
        (0, "Rookie Agent", Some(("Field Courier", 20))),
        (19, "Rookie Agent", Some(("Field Courier", 1))),
        (20, "Field Courier", Some(("Case Officer", 25))),
        (44, "Field Courier", Some(("Case Officer", 1))),
        (45, "Case Officer", Some(("Station Chief", 30))),
        (74, "Case Officer", Some(("Station Chief", 1))),
        (75, "Station Chief", Some(("Spymaster", 45))),
        (119, "Station Chief", Some(("Spymaster", 1))),
        (120, "Spymaster", Some(("Chief of Intelligence", 60))),
        (179, "Spymaster", Some(("Chief of Intelligence", 1))),
        (180, "Chief of Intelligence", None),
        (999, "Chief of Intelligence", None),
    ];
    for (score, title, next) in cases {
        assert_eq!(rank_title(score), title);
        assert_eq!(next_rank(score), next);
    }
}

#[test]
fn score_breakdown_rewards_evidence_without_farming_rejudges() {
    let mut contexts = BTreeMap::new();
    contexts.insert(1, context("group-a", &["passed", "failing"], &["failing"]));
    let mut judgments = vec![
        judgment(
            1,
            "alice",
            Cause::Product,
            Evidence::Decisive,
            Some(screenshot("screenshots/step-1.png", Some("passed"))),
        ),
        judgment(
            2,
            "alice",
            Cause::Test,
            Evidence::Decisive,
            Some(log_mark()),
        ),
        judgment(
            3,
            "alice",
            Cause::Test,
            Evidence::Insufficient,
            Some(screenshot("screenshots/failing-2.png", None)),
        ),
        judgment(4, "alice", Cause::Infrastructure, Evidence::Decisive, None),
        judgment(1, "alice", Cause::Product, Evidence::Decisive, None),
        judgment(
            4,
            "alice",
            Cause::Infrastructure,
            Evidence::Decisive,
            Some(screenshot("screenshots/failing-3.png", Some("failing"))),
        ),
        judgment(
            5,
            "bob",
            Cause::Product,
            Evidence::Decisive,
            Some(screenshot("screenshots/step-1.png", None)),
        ),
    ];
    judgments[0].cause_rating = CauseRating::DisagreeKeep;
    let published = BTreeSet::new();
    let report = evaluate_progress(&judgments, &[], "alice", &contexts, &published);
    assert_eq!(report.cases, 4);
    assert_eq!(report.score.decisive_cases, 3 * POINTS_DECISIVE_CASE);
    assert_eq!(report.score.evidence_marks, 3 * POINTS_EVIDENCE_MARK);
    assert_eq!(
        report.score.passed_module_evidence,
        POINTS_PASSED_MODULE_EVIDENCE
    );
    assert_eq!(
        report.score.total,
        3 * POINTS_DECISIVE_CASE + 3 * POINTS_EVIDENCE_MARK + POINTS_PASSED_MODULE_EVIDENCE
    );
    assert_eq!(report.personal_highscore, report.score.total);
    assert_eq!(report.rank, "Field Courier");
    assert_eq!(
        module_name_from_screenshot("screenshots/my-module-12.png").as_deref(),
        Some("my-module")
    );
    assert_eq!(
        module_name_from_screenshot("shots/plain.png").as_deref(),
        Some("plain")
    );
    assert_eq!(
        module_name_from_screenshot("shots/name-foo.png").as_deref(),
        Some("name-foo")
    );
    assert_eq!(
        module_name_from_screenshot("shots/-2.png").as_deref(),
        Some("-2")
    );
    assert_eq!(module_name_from_screenshot("shots/.png"), None);
    assert_eq!(module_name_from_screenshot(""), None);

    let mut passing_context = BTreeMap::new();
    passing_context.insert(10, context("g", &["failing", "later-passed"], &["failing"]));
    passing_context.insert(11, context("g", &["passed"], &[]));
    passing_context.insert(12, context("g", &["passed"], &["passed"]));
    let edge_judgments = vec![
        judgment(
            10,
            "alice",
            Cause::Product,
            Evidence::Decisive,
            Some(screenshot("screenshots/later-passed-1.png", None)),
        ),
        judgment(
            11,
            "alice",
            Cause::Product,
            Evidence::Decisive,
            Some(screenshot("screenshots/passed-1.png", Some(" "))),
        ),
        judgment(
            12,
            "alice",
            Cause::Product,
            Evidence::Decisive,
            Some(screenshot("screenshots/passed-1.png", Some("passed"))),
        ),
        judgment(
            13,
            "alice",
            Cause::Product,
            Evidence::Decisive,
            Some(log_mark()),
        ),
    ];
    let report = evaluate_progress(&edge_judgments, &[], "alice", &passing_context, &published);
    assert_eq!(report.score.passed_module_evidence, 0);
}

#[test]
fn achievements_cover_every_example() {
    let mut contexts = BTreeMap::new();
    contexts.insert(1, context("group-a", &["passed", "failing"], &["failing"]));
    contexts.insert(2, context("group-b", &["failing"], &["failing"]));
    contexts.insert(3, context("group-c", &["failing"], &["failing"]));
    let judgments = vec![
        judgment(
            1,
            "alice",
            Cause::Product,
            Evidence::Decisive,
            Some(screenshot("screenshots/passed-1.png", Some("passed"))),
        ),
        judgment(
            2,
            "alice",
            Cause::Test,
            Evidence::Decisive,
            Some(log_mark()),
        ),
        judgment(3, "alice", Cause::Test, Evidence::Insufficient, None),
        judgment(
            4,
            "alice",
            Cause::Test,
            Evidence::Decisive,
            Some(screenshot("screenshots/failing-1.png", None)),
        ),
    ];
    let others = vec![judgment(
        1,
        "bob",
        Cause::Product,
        Evidence::Decisive,
        Some(screenshot("screenshots/passed-1.png", Some("passed"))),
    )];
    let published: BTreeSet<u64> = [1_u64].into_iter().collect();
    let report = evaluate_progress(&judgments, &others, "alice", &contexts, &published);
    for achievement in &report.achievements {
        assert!(achievement.earned, "{}", achievement.id.id());
        assert!(!achievement.title.is_empty());
        assert!(!achievement.description.is_empty());
    }
    for id in AchievementId::ALL {
        assert!(!id.id().is_empty());
        assert!(!id.title().is_empty());
        assert!(!id.description().is_empty());
    }
    assert_eq!(report.achievements.len(), AchievementId::ALL.len());

    let mut no_context = BTreeMap::new();
    no_context.insert(20, JobContext::default());
    let fallback = evaluate_progress(
        &[
            judgment(
                20,
                "alice",
                Cause::Test,
                Evidence::Decisive,
                Some(log_mark()),
            ),
            judgment(
                21,
                "alice",
                Cause::Test,
                Evidence::Decisive,
                Some(log_mark()),
            ),
            judgment(
                22,
                "alice",
                Cause::Test,
                Evidence::Decisive,
                Some(log_mark()),
            ),
        ],
        &[],
        "alice",
        &no_context,
        &BTreeSet::new(),
    );
    let group_achievement = fallback
        .achievements
        .iter()
        .find(|achievement| achievement.id == AchievementId::ManyTestGroups)
        .unwrap();
    assert!(group_achievement.earned);
    let blind = fallback
        .achievements
        .iter()
        .find(|achievement| achievement.id == AchievementId::BlindAgreement)
        .unwrap();
    assert!(!blind.earned);
    let published_achievement = fallback
        .achievements
        .iter()
        .find(|achievement| achievement.id == AchievementId::Published)
        .unwrap();
    assert!(!published_achievement.earned);

    let empty = evaluate_progress(&[], &[], "nobody", &contexts, &BTreeSet::new());
    assert_eq!(empty.cases, 0);
    assert_eq!(empty.personal_highscore, 0);
    assert_eq!(empty.rank, "Rookie Agent");
    assert_eq!(empty.points_to_next_rank, Some(20));
    assert!(
        empty
            .achievements
            .iter()
            .all(|achievement| !achievement.earned)
    );
}

#[test]
fn leaderboard_sorts_and_reports_published_counts() {
    let contexts = BTreeMap::new();
    let judgments = vec![
        judgment(
            1,
            "alice",
            Cause::Product,
            Evidence::Decisive,
            Some(log_mark()),
        ),
        judgment(
            2,
            "alice",
            Cause::Product,
            Evidence::Decisive,
            Some(log_mark()),
        ),
        judgment(
            1,
            "bob",
            Cause::Product,
            Evidence::Decisive,
            Some(log_mark()),
        ),
        judgment(1, "carol", Cause::Test, Evidence::Decisive, None),
        judgment(2, "dave", Cause::Test, Evidence::Decisive, None),
    ];
    let published: BTreeMap<String, BTreeSet<u64>> = [(
        "alice".to_string(),
        [1_u64].into_iter().collect::<BTreeSet<u64>>(),
    )]
    .into_iter()
    .collect();
    let rows = leaderboard(&judgments, &contexts, &published);
    let players: Vec<&str> = rows.iter().map(|row| row.player.as_str()).collect();
    assert_eq!(players, vec!["alice", "bob", "carol", "dave"]);
    assert_eq!(rows[0].score, 20);
    assert_eq!(rows[0].cases, 2);
    assert!(rows[0].achievements_earned >= 2);
    assert_eq!(rows[1].score, 10);
    assert_eq!(rows[2].score, 8);
    assert_eq!(rows[2].cases, 1);
    assert_eq!(rows[3].score, 8);
    assert_eq!(rows[3].cases, 1);
    assert!(leaderboard(&[], &contexts, &published).is_empty());
}

#[test]
fn comparison_hides_until_judged_and_states_agreement() {
    let mut alice = judgment(
        1,
        "alice",
        Cause::Test,
        Evidence::Decisive,
        Some(log_mark()),
    );
    alice.severity = Severity::Critical;
    let judgments = vec![
        judgment(1, "alice", Cause::Product, Evidence::Insufficient, None),
        alice.clone(),
        judgment(1, "bob", Cause::Test, Evidence::Decisive, Some(log_mark())),
        judgment(
            1,
            "carol",
            Cause::Product,
            Evidence::Decisive,
            Some(log_mark()),
        ),
        judgment(
            2,
            "alice",
            Cause::Test,
            Evidence::Decisive,
            Some(log_mark()),
        ),
    ];
    assert!(compare_job(&judgments, "alice", 1, false).is_none());
    assert!(compare_job(&judgments, "alice", 99, true).is_none());
    let comparison = compare_job(&judgments, "alice", 1, true).unwrap();
    assert_eq!(comparison.job_id, 1);
    assert_eq!(comparison.viewer_cause, Cause::Test);
    assert_eq!(comparison.viewer_evidence, Evidence::Decisive);
    assert_eq!(comparison.agreement_note, AGREEMENT_NOTE);
    assert_eq!(comparison.entries.len(), 2);
    assert_eq!(comparison.entries[0].player, "bob");
    assert!(comparison.entries[0].agrees_with_viewer);
    assert_eq!(comparison.entries[0].severity, Severity::NonCritical);
    assert_eq!(comparison.entries[1].player, "carol");
    assert!(!comparison.entries[1].agrees_with_viewer);
    let quiet = compare_job(&judgments, "alice", 2, true).unwrap();
    assert!(quiet.entries.is_empty());
    let all = compare_jobs(&judgments, "alice");
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].job_id, 1);
    assert_eq!(all[1].job_id, 2);
}

#[test]
fn published_judgments_respect_comment_filter() {
    let comments = vec![
        JobComment {
            id: 1,
            user_name: "bob".to_string(),
            text: "**Control Room judgment** v1\n\n- cause: test · evidence: decisive · product defect: no · severity: non-critical\n- llm: classification agree · BISECT right · Restart wrong · reasons grounded\n- definitions: 1 · note: none\n\nflag:verbatim".to_string(),
            created: None,
            updated: None,
        },
        JobComment {
            id: 2,
            user_name: "alice".to_string(),
            text: "**Control Room judgment** v1\ncause: product · evidence: decisive · product defect: yes · severity: critical\nllm: classification disagree · BISECT right · Restart right · reasons missed-cause\ndefinitions: 1 · note: mine\nflag:verbatim".to_string(),
            created: None,
            updated: None,
        },
        JobComment {
            id: 3,
            user_name: "bob".to_string(),
            text: "**LLM Investigation summary:** not a judgment".to_string(),
            created: None,
            updated: None,
        },
    ];
    let hidden = published_judgments_from_comments(7, "test@64", &comments, "alice", false);
    assert_eq!(hidden.len(), 1);
    assert_eq!(hidden[0].player, "alice");
    assert_eq!(hidden[0].cause, Cause::Product);
    let visible = published_judgments_from_comments(7, "test@64", &comments, "alice", true);
    assert_eq!(visible.len(), 2);
    assert_eq!(visible[0].player, "bob");
    assert_eq!(visible[0].evidence_mark, None);
    assert_eq!(visible[1].note.as_deref(), Some("mine"));
}
