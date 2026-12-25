use std::collections::BTreeMap;

use ocr_core::judgment::{CauseRating, EvidenceMark, GateRating, Judgment, ReasonRating};
use ocr_core::report::*;
use ocr_core::taxonomy::{Cause, DEFINITIONS_VERSION, Evidence, Severity};
use ocr_core::{LlmComment, Novelty, ProductDefect, Snapshot};

fn snapshot(settings: &[(&str, &str)]) -> Snapshot {
    Snapshot {
        job_id: 6425326,
        name: "opensuse-Tumbleweed-NET-arm-install_only".to_string(),
        test: Some("install_only".to_string()),
        result: "failed".to_string(),
        group: Some("group".to_string()),
        group_id: Some(1),
        settings: settings
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect(),
        fetched_at: "now".to_string(),
        novelty: Novelty::New,
        llm_comment: LlmComment {
            raw: "**LLM Investigation summary:** product broke".to_string(),
            summary: "LLM **summary** line\nsecond line".to_string(),
            classification: Some(Cause::Product),
            product_defect: Some(ProductDefect::Yes),
            evidence: Some(Evidence::Decisive),
            severity: Some(Severity::Critical),
            novelty: Some(Novelty::New),
            action: None,
            bisect: Some(true),
            restart: Some(false),
        },
        failing_modules: vec![],
        screenshots: vec![],
        needle_images: vec![],
        serial_log_excerpt: None,
        serial_log_file: None,
        serial_log_start_line: None,
        autoinst_log_path: None,
        timeline: vec![],
    }
}

fn judgment(
    cause: Cause,
    evidence: Evidence,
    mark: Option<EvidenceMark>,
    note: Option<&str>,
) -> Judgment {
    Judgment {
        job_id: 6425326,
        test_name: "install_only".to_string(),
        player: "alice".to_string(),
        definitions_version: DEFINITIONS_VERSION.to_string(),
        blind_cause: cause,
        cause,
        evidence,
        evidence_mark: mark,
        missing_reason: None,
        severity: Severity::Critical,
        cause_rating: CauseRating::Agree,
        bisect: GateRating::Right,
        restart: GateRating::Wrong,
        reasons: ReasonRating::Grounded,
        note: note.map(str::to_string),
    }
}

fn parse_url(url: &str) -> (String, BTreeMap<String, String>) {
    let (base, query) = url.split_once('?').expect("query");
    let params = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (decode(key), decode(value)))
        .collect();
    (base.to_string(), params)
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("00");
                decoded.push(u8::from_str_radix(hex, 16).unwrap_or(0));
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).unwrap()
}

#[test]
fn report_actions_follow_product_defect_and_cause() {
    let product = judgment(
        Cause::Product,
        Evidence::Decisive,
        Some(EvidenceMark::LogLineRange {
            file: "autoinst-log.txt".to_string(),
            start_line: 1,
            end_line: 2,
        }),
        None,
    );
    assert_eq!(
        report_actions_for_judgment(&product),
        vec![ReportActionKind::ProductBug]
    );
    assert_eq!(ReportActionKind::ProductBug.label(), "Report product bug");
    assert_eq!(ReportActionKind::TestIssue.label(), "Report test issue");
    let test = judgment(Cause::Test, Evidence::Decisive, None, None);
    assert_eq!(
        report_actions_for_judgment(&test),
        vec![ReportActionKind::TestIssue]
    );
    let infrastructure = judgment(Cause::Infrastructure, Evidence::Decisive, None, None);
    assert_eq!(
        report_actions_for_judgment(&infrastructure),
        vec![ReportActionKind::TestIssue]
    );
    let unproven_product = judgment(Cause::Product, Evidence::Insufficient, None, None);
    assert!(report_actions_for_judgment(&unproven_product).is_empty());
    let unproven_test = judgment(Cause::Test, Evidence::Insufficient, None, None);
    assert_eq!(
        report_actions_for_judgment(&unproven_test),
        vec![ReportActionKind::TestIssue]
    );
}

#[test]
fn product_bug_url_for_opensuse_tumbleweed_has_exact_prefill() {
    let snapshot = snapshot(&[
        ("DISTRI", "opensuse"),
        ("VERSION", "Tumbleweed"),
        ("FLAVOR", "NET"),
        ("ARCH", "arm"),
        ("TEST", "install_only"),
        ("MACHINE", "aarch32"),
        ("BUILD", "20261223"),
        ("JOB_DESCRIPTION", "Installs the system\nwith tests"),
    ]);
    let judgment = judgment(
        Cause::Product,
        Evidence::Decisive,
        Some(EvidenceMark::LogLineRange {
            file: "autoinst-log.txt".to_string(),
            start_line: 10,
            end_line: 12,
        }),
        Some("  line one\nline two\tflag:verbatim  "),
    );
    let url = product_bug_report_url(
        "https://openqa.opensuse.org/",
        &snapshot,
        &judgment,
        "start_install",
        1,
    )
    .expect("url");
    let (base, params) = parse_url(&url);
    assert_eq!(base, "https://bugzilla.opensuse.org/enter_bug.cgi");
    assert_eq!(
        params.get("short_desc").map(String::as_str),
        Some("[QE][Build 20261223] openQA test fails in start_install")
    );
    assert_eq!(
        params.get("product").map(String::as_str),
        Some("openSUSE Tumbleweed")
    );
    assert_eq!(
        params.get("bug_file_loc").map(String::as_str),
        Some("https://openqa.opensuse.org/tests/6425326/modules/start_install/steps/1")
    );
    assert_eq!(params.get("cf_foundby").map(String::as_str), Some("openQA"));
    assert_eq!(params.get("cf_blocker").map(String::as_str), Some("Yes"));
    let comment = params.get("comment").expect("comment");
    assert!(comment.contains("## Observation"));
    assert!(comment.contains(
        "openQA test in scenario `opensuse-Tumbleweed-NET-arm-install_only@aarch32` fails in"
    ));
    assert!(comment.contains(
        "[start_install](https://openqa.opensuse.org/tests/6425326/modules/start_install/steps/1)"
    ));
    assert!(comment.contains("## Test suite description\nInstalls the system\nwith tests"));
    assert!(comment.contains(
        "Fails since (at least) Build [20261223](https://openqa.opensuse.org/tests/6425326) (current job)"
    ));
    assert!(comment.contains("Last good: (unknown) (or more recent)"));
    assert!(comment.contains(
        "Always latest result in this scenario: [latest](https://openqa.opensuse.org/tests/latest?arch=arm&distri=opensuse&flavor=NET&machine=aarch32&test=install_only&version=Tumbleweed)"
    ));
    assert!(comment.contains("## Control Room verdict"));
    assert!(comment.contains("- cause: product"));
    assert!(comment.contains("- evidence: decisive"));
    assert!(comment.contains("- product defect: yes"));
    assert!(comment.contains("- severity: critical"));
    assert!(comment.contains("- score: 10"));
    assert!(comment.contains("- module: start_install step: 1"));
    assert!(comment.contains("- evidence location: log autoinst-log.txt:10-12"));
    assert!(comment.contains("- note: line one line two"));
    assert!(!comment.contains("flag"));
    assert!(comment.contains("- job: https://openqa.opensuse.org/tests/6425326"));
    assert!(comment.contains("- LLM verdict classification: product"));
    assert!(comment.contains("- LLM verdict summary: LLM **summary** line second line"));
    assert!(
        comment.contains("- rating: cause agree · BISECT right · Restart wrong · reasons grounded")
    );
}

#[test]
fn product_bug_url_maps_distri_flavor_and_version_like_opensuse_plugin() {
    let cases = [
        (
            "sle",
            "12",
            "Server",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "SUSE Linux Enterprise Server 12 (SLES 12)",
        ),
        (
            "sle",
            "15-SP3",
            "Server-Updates",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "PUBLIC SUSE Linux Enterprise Server 15 SP3",
        ),
        (
            "sle",
            "15 SP4",
            "Desktop-Incidents",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "PUBLIC SUSE Linux Enterprise Desktop 15 SP4",
        ),
        (
            "sle",
            "15 SP2",
            "SAP",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "SUSE Linux Enterprise for SAP Applications 15 SP2",
        ),
        (
            "sle",
            "12",
            "Leanos",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "SUSE Linux Enterprise Server 12",
        ),
        (
            "sle",
            "12",
            "Installer",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "SUSE Linux Enterprise Server 12",
        ),
        (
            "sle",
            "15 SP2",
            "WeirdFlavor",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "SUSE Linux Enterprise Server 15 SP2",
        ),
        (
            "sle",
            "15",
            "Desktop",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "SUSE Linux Enterprise Desktop 15",
        ),
        (
            "sle",
            "Tumbleweed",
            "Desktop",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "SUSE Linux Enterprise Desktop Tumbleweed",
        ),
        (
            "sle",
            "15 SPx",
            "Desktop",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "SUSE Linux Enterprise Desktop 15 SPx",
        ),
        (
            "sle",
            "15",
            "",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "SUSE Linux Enterprise ",
        ),
        (
            "sle-micro",
            "6.1",
            "",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "SUSE Linux Micro 6.1",
        ),
        (
            "sle-micro",
            "6.0",
            "",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "SUSE Linux Enterprise Micro 6.0",
        ),
        (
            "opensuse",
            "Leap",
            "NET",
            "https://bugzilla.opensuse.org/enter_bug.cgi",
            "openSUSE Distribution",
        ),
        (
            "microos",
            "Tumbleweed",
            "Container",
            "https://bugzilla.opensuse.org/enter_bug.cgi",
            "openSUSE Tumbleweed",
        ),
        (
            "kubic",
            "1",
            "",
            "https://bugzilla.opensuse.org/enter_bug.cgi",
            "openSUSE ",
        ),
        (
            "caasp",
            "4.5",
            "",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "SUSE CaaS Platform 4",
        ),
        (
            "caasp",
            "4.2.1",
            "",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "SUSE CaaS Platform 4.1",
        ),
        (
            "caasp",
            "4",
            "",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "SUSE CaaS Platform 4",
        ),
        (
            "alp",
            "1",
            "",
            "https://bugzilla.suse.com/enter_bug.cgi",
            "ALP ",
        ),
        (
            "openqa",
            "",
            "",
            "https://progress.opensuse.org/projects/openqav3/issues/new",
            "UNKNOWN DISTRI openQA",
        ),
    ];
    let judgment = judgment(Cause::Product, Evidence::Decisive, None, None);
    for (distri, version, flavor, expected_base, expected_product) in cases {
        let snapshot = snapshot(&[
            ("DISTRI", distri),
            ("VERSION", version),
            ("FLAVOR", flavor),
            ("ARCH", "x86_64"),
            ("TEST", "test"),
            ("MACHINE", "64bit"),
            ("BUILD", "1"),
        ]);
        let url = product_bug_report_url(
            "https://openqa.opensuse.org",
            &snapshot,
            &judgment,
            "mod",
            2,
        )
        .expect("url");
        let (base, params) = parse_url(&url);
        assert_eq!(base, expected_base, "base for {distri}");
        assert_eq!(
            params.get("product").map(String::as_str),
            Some(expected_product),
            "product for {distri} {flavor} {version}"
        );
    }

    let unknown = snapshot(&[("DISTRI", "mystery"), ("BUILD", "1")]);
    let url = product_bug_report_url(
        "https://openqa.opensuse.org/",
        &unknown,
        &judgment,
        "mod",
        1,
    )
    .expect("fallback");
    assert_eq!(
        url,
        "https://openqa.opensuse.org/tests/6425326/modules/mod/steps/1"
    );
    let missing_distri = snapshot(&[("BUILD", "1")]);
    assert_eq!(
        product_bug_report_url(
            "https://openqa.opensuse.org",
            &missing_distri,
            &judgment,
            "mod",
            1
        ),
        Some("https://openqa.opensuse.org/tests/6425326/modules/mod/steps/1".to_string())
    );
    assert_eq!(
        product_bug_report_url(
            "   ",
            &snapshot(&[("DISTRI", "opensuse")]),
            &judgment,
            "mod",
            1
        ),
        None
    );
}

#[test]
fn test_issue_url_has_progress_template_and_verdict() {
    let snapshot = snapshot(&[
        ("DISTRI", "opensuse"),
        ("VERSION", "Tumbleweed"),
        ("FLAVOR", "NET"),
        ("ARCH", "x86_64"),
        ("TEST", "install_only"),
        ("MACHINE", "64bit"),
        ("BUILD", "20261223"),
    ]);
    let report_judgment = judgment(
        Cause::Test,
        Evidence::Decisive,
        Some(EvidenceMark::ScreenshotRegion {
            screenshot: "screenshots/one.png".to_string(),
            x: 1,
            y: 2,
            width: 30,
            height: 40,
            module: Some("marked_module".to_string()),
            step: Some(2),
        }),
        Some("needs a needle update"),
    );
    let url = test_issue_report_url(
        "https://openqa.opensuse.org/",
        &snapshot,
        &report_judgment,
        "install_only",
        2,
    )
    .expect("url");
    let (base, params) = parse_url(&url);
    assert_eq!(
        base,
        "https://progress.opensuse.org/projects/openqatests/issues/new"
    );
    assert_eq!(
        params.get("issue[subject]").map(String::as_str),
        Some("test fails in install_only")
    );
    assert_eq!(
        params.get("issue[category_id]").map(String::as_str),
        Some("152")
    );
    let description = params.get("issue[description]").expect("description");
    assert!(description.contains("## Observation"));
    assert!(description.contains(
        "openQA test in scenario `opensuse-Tumbleweed-NET-x86_64-install_only@64bit` fails in"
    ));
    assert!(description.contains(
        "[install_only](https://openqa.opensuse.org/tests/6425326/modules/install_only/steps/2)"
    ));
    assert!(description.contains("- cause: test"));
    assert!(description.contains("- evidence location: screenshot screenshots/one.png region 1,2 30x40 module marked_module step 2"));
    assert!(description.contains("- note: needs a needle update"));
    assert!(description.contains("- job: https://openqa.opensuse.org/tests/6425326"));

    let infrastructure = judgment(
        Cause::Infrastructure,
        Evidence::Insufficient,
        Some(EvidenceMark::LogLineRange {
            file: "autoinst-log.txt".to_string(),
            start_line: 7,
            end_line: 7,
        }),
        Some("   "),
    );
    let url = test_issue_report_url(
        "https://openqa.opensuse.org",
        &snapshot,
        &infrastructure,
        "",
        0,
    )
    .expect("url");
    let (_, params) = parse_url(&url);
    let description = params.get("issue[description]").expect("description");
    assert!(description.contains("- evidence location: log autoinst-log.txt:7"));
    assert!(!description.contains("- note:"));
    assert!(description.contains("- module: unknown step: 1"));
    let no_mark = judgment(Cause::Test, Evidence::Insufficient, None, None);
    let url = test_issue_report_url("https://openqa.opensuse.org", &snapshot, &no_mark, "mod", 1)
        .expect("url");
    let (_, params) = parse_url(&url);
    let description = params.get("issue[description]").expect("description");
    assert!(description.contains("- evidence location: none"));
    assert!(description.contains("- LLM verdict summary: LLM **summary** line second line"));
    let screenshot_without_step = judgment(
        Cause::Test,
        Evidence::Decisive,
        Some(EvidenceMark::ScreenshotRegion {
            screenshot: "screenshots/two.png".to_string(),
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            module: None,
            step: None,
        }),
        None,
    );
    let url = test_issue_report_url(
        "https://openqa.opensuse.org",
        &snapshot,
        &screenshot_without_step,
        "mod",
        1,
    )
    .expect("url");
    let (_, params) = parse_url(&url);
    let description = params.get("issue[description]").expect("description");
    assert!(
        description
            .contains("- evidence location: screenshot screenshots/two.png region 0,0 1x1\n")
    );
    assert_eq!(
        test_issue_report_url(" ", &snapshot, &report_judgment, "mod", 1),
        None
    );
}

#[test]
fn special_characters_are_encoded_and_long_note_and_summary_are_bounded() {
    let mut snapshot = snapshot(&[
        ("DISTRI", "opensuse"),
        ("VERSION", "Tumbleweed"),
        ("FLAVOR", "NET"),
        ("ARCH", "x86_64"),
        ("TEST", "install_only"),
        ("MACHINE", "64bit"),
        ("BUILD", "1"),
        ("JOB_DESCRIPTION", "special & chars/ä"),
    ]);
    snapshot.llm_comment.summary = "s".repeat(1200);
    let long_note = format!("  hello\u{0007}\n{}\nflag:verbatim", "x".repeat(600));
    let judgment = judgment(
        Cause::Test,
        Evidence::Decisive,
        Some(EvidenceMark::LogLineRange {
            file: "autoinst-log.txt".to_string(),
            start_line: 1,
            end_line: 1,
        }),
        Some(&long_note),
    );
    let url = test_issue_report_url(
        "https://openqa.opensuse.org/",
        &snapshot,
        &judgment,
        "my module/ä&b",
        3,
    )
    .expect("url");
    let (base, params) = parse_url(&url);
    assert_eq!(
        base,
        "https://progress.opensuse.org/projects/openqatests/issues/new"
    );
    assert_eq!(
        params.get("issue[subject]").map(String::as_str),
        Some("test fails in my module/ä&b")
    );
    let description = params.get("issue[description]").expect("description");
    assert!(description.contains("modules/my%20module%2F%C3%A4%26b/steps/3"));
    assert!(description.contains("## Test suite description\nspecial & chars/ä"));
    assert!(!description.contains("flag"));
    let note_line = description
        .lines()
        .find(|line| line.starts_with("- note: "))
        .expect("note line");
    assert!(note_line.chars().count() <= MAX_REPORT_NOTE_CHARS + 8);
    assert!(note_line.ends_with("..."));
    assert!(!note_line.contains('\u{0007}'));
    let summary_line = description
        .lines()
        .find(|line| line.starts_with("- LLM verdict summary: "))
        .expect("summary line");
    assert_eq!(
        summary_line
            .trim_start_matches("- LLM verdict summary: ")
            .chars()
            .count(),
        MAX_REPORT_SUMMARY_CHARS
    );
    assert!(url.contains("%20") || params.contains_key("issue[description]"));
    assert!(!url.contains("flag"));
    assert!(!url.contains("password"));

    let mut empty_summary = snapshot.clone();
    empty_summary.llm_comment.summary.clear();
    empty_summary.llm_comment.classification = None;
    let url = test_issue_report_url(
        "https://openqa.opensuse.org",
        &empty_summary,
        &judgment,
        "mod",
        1,
    )
    .expect("url");
    let (_, params) = parse_url(&url);
    let description = params.get("issue[description]").expect("description");
    assert!(description.contains("- LLM verdict classification: unknown"));
    assert!(description.contains("- LLM verdict summary: none"));
}

#[test]
fn missing_job_metadata_uses_empty_description_unknown_build_and_no_machine() {
    let snapshot = snapshot(&[("DISTRI", "opensuse"), ("TEST", "install_only")]);
    let verdict = judgment(Cause::Test, Evidence::Decisive, None, None);
    let url = test_issue_report_url("https://openqa.opensuse.org", &snapshot, &verdict, "mod", 1)
        .expect("url");
    let (_, params) = parse_url(&url);
    let description = params.get("issue[description]").expect("description");
    assert!(description.contains("openQA test in scenario `opensuse----install_only` fails in"));
    assert!(description.contains("## Test suite description\n\n\n## Reproducible"));
    assert!(description.contains(
        "Fails since (at least) Build [unknown](https://openqa.opensuse.org/tests/6425326) (current job)"
    ));
}
