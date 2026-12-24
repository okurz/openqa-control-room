use ocr_core::LlmComment;

use super::text::{reflow_paragraphs, wrap_text};

fn reveal_facts_line(llm: &LlmComment) -> Option<String> {
    let mut facts = Vec::new();
    if let Some(cause) = llm.classification {
        facts.push(format!("classification: {}", cause.as_str()));
    }
    if let Some(defect) = llm.product_defect {
        facts.push(format!("product defect: {}", defect.as_str()));
    }
    if let Some(evidence) = llm.evidence {
        facts.push(format!("evidence: {}", evidence.as_str()));
    }
    if let Some(severity) = llm.severity {
        facts.push(format!("severity: {}", severity.as_str()));
    }
    if let Some(bisect) = llm.bisect {
        facts.push(format!("BISECT: {}", if bisect { "yes" } else { "no" }));
    }
    if let Some(restart) = llm.restart {
        facts.push(format!("Restart: {}", if restart { "yes" } else { "no" }));
    }
    if let Some(action) = llm.action.as_deref() {
        facts.push(format!("action: {action}"));
    }
    if facts.is_empty() {
        None
    } else {
        Some(format!("LLM: {}", facts.join(" · ")))
    }
}

pub fn reveal_text(llm: &LlmComment, width: usize) -> String {
    let mut sections = Vec::new();
    let has_summary = !llm.summary.trim().is_empty();
    if has_summary {
        let mut summary = vec!["Summary:".to_string()];
        summary.extend(reflow_paragraphs(llm.summary.trim(), width));
        sections.push(summary.join("\n"));
    }
    if let Some(facts) = reveal_facts_line(llm) {
        sections.push(wrap_text(&facts, width).join("\n"));
    }
    if !has_summary && !llm.raw.trim().is_empty() {
        let mut raw = vec!["Raw comment:".to_string()];
        raw.extend(reflow_paragraphs(&llm.raw, width));
        sections.push(raw.join("\n"));
    }
    sections.join("\n\n")
}
