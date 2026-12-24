use ocr_core::taxonomy::*;

#[test]
fn round_trips_every_cause_and_its_text_form() {
    for (cause, text, label) in [
        (Cause::Infrastructure, "infrastructure", "infra"),
        (Cause::Test, "test", "test"),
        (Cause::Product, "product", "product"),
    ] {
        assert_eq!(cause.as_str(), text);
        assert_eq!(Cause::parse(text), Some(cause));
        assert_eq!(cause.dataset_label(), label);
        let json = serde_json::to_string(&cause).unwrap();
        assert_eq!(serde_json::from_str::<Cause>(&json).unwrap(), cause);
    }
    assert_eq!(Cause::parse("Product bug"), Some(Cause::Product));
    assert_eq!(Cause::parse("Test issue"), Some(Cause::Test));
    assert_eq!(
        Cause::parse("Infrastructure problem"),
        Some(Cause::Infrastructure)
    );
    assert_eq!(Cause::parse("infra"), Some(Cause::Infrastructure));
    assert_eq!(Cause::parse("something else"), None);
}

#[test]
fn formats_all_small_enums_as_taxonomy_strings() {
    assert_eq!(Evidence::Decisive.as_str(), "decisive");
    assert_eq!(Evidence::Insufficient.as_str(), "insufficient");
    assert_eq!(
        MissingReason::TestReportsNothing.as_str(),
        "test-reports-nothing"
    );
    assert_eq!(MissingReason::FileNotUploaded.as_str(), "file-not-uploaded");
    assert_eq!(MissingReason::Unknown.as_str(), "unknown");
    assert_eq!(Severity::Critical.as_str(), "critical");
    assert_eq!(Severity::NonCritical.as_str(), "non-critical");
    assert_eq!(Severity::Unknown.as_str(), "unknown");
    assert_eq!(ProductDefect::Yes.as_str(), "yes");
    assert_eq!(ProductDefect::No.as_str(), "no");
    assert_eq!(ProductDefect::Unproven.as_str(), "unproven");
    assert_eq!(ProductDefect::parse("yes"), Some(ProductDefect::Yes));
    assert_eq!(ProductDefect::parse("no"), Some(ProductDefect::No));
    assert_eq!(
        ProductDefect::parse("unproven"),
        Some(ProductDefect::Unproven)
    );
    assert_eq!(ProductDefect::parse("maybe"), None);
    assert_eq!(Novelty::New.as_str(), "new");
    assert_eq!(Novelty::Recurring.as_str(), "recurring");
    assert_eq!(Novelty::Unknown.as_str(), "unknown");
    assert_eq!(Novelty::parse("new"), Some(Novelty::New));
    assert_eq!(Novelty::parse("recurring"), Some(Novelty::Recurring));
    assert_eq!(Novelty::parse("unknown"), Some(Novelty::Unknown));
    assert_eq!(Novelty::parse("rare"), None);
}

#[test]
fn derives_product_defect_from_cause_and_evidence() {
    assert_eq!(
        derive_product_defect(Cause::Product, Evidence::Decisive),
        ProductDefect::Yes
    );
    assert_eq!(
        derive_product_defect(Cause::Test, Evidence::Decisive),
        ProductDefect::No
    );
    assert_eq!(
        derive_product_defect(Cause::Infrastructure, Evidence::Decisive),
        ProductDefect::No
    );
    assert_eq!(
        derive_product_defect(Cause::Test, Evidence::Insufficient),
        ProductDefect::Unproven
    );
}

#[test]
fn exposes_three_ordered_questions_with_definitions_and_examples() {
    assert_eq!(QUESTIONS.len(), 3);
    assert_eq!(QUESTIONS[0].cause, Cause::Infrastructure);
    assert_eq!(QUESTIONS[1].cause, Cause::Test);
    assert_eq!(QUESTIONS[2].cause, Cause::Product);
    assert_eq!(DEFINITIONS_VERSION, "2");
    assert_eq!(
        QUESTIONS[0].prompt,
        "Is the execution environment the only reason for this failure?"
    );
    assert!(
        QUESTIONS[0]
            .definition
            .starts_with("Environment means the worker or VM host")
    );
    assert_eq!(QUESTIONS[1].prompt, "Is the test wrong?");
    assert!(
        QUESTIONS[1]
            .definition
            .starts_with("Say yes if the test has to change:")
    );
    assert_eq!(QUESTIONS[2].prompt, "Is the product broken?");
    assert!(
        QUESTIONS[2]
            .definition
            .starts_with("Say yes if the software under test does not do")
    );
    assert!(QUESTIONS[0].example.contains("Worker stopped"));
    assert!(QUESTIONS[1].example.contains("investigation diff"));
    assert!(QUESTIONS[2].example.contains("last good build"));
    for question in QUESTIONS {
        assert!(!question.prompt.is_empty());
        assert!(!question.definition.is_empty());
        assert!(!question.example.is_empty());
    }
}
