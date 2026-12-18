//! Deterministic 200-question eval harness (plan §5.4/§24).
//!
//! Honesty note: this is a *generated* golden set over a generated
//! corpus (fixed seed, no randomness at runtime), built to regression-
//! test retrieval paths — exact identifiers, paraphrase/synonym,
//! typos, Urdu/Roman-Urdu, table/code identifiers, multi-term, and
//! not-in-corpus negatives. It is not a human-labelled benchmark and
//! EVAL.md says so; the sample-corpus golden questions
//! (documentation/queries.tsv) remain the human-written set.
//!
//! Metrics: recall@5 per category, plus an answer-quality proxy —
//! golden-QA recall inside goal packages at several budgets, citation
//! verification rate, and token savings vs naive dump. That proxy is
//! how "answer quality vs token reduction" is measured without a
//! human/LLM judge; EVAL.md documents the full design and its limits.

use crate::{GoalOptions, Index};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct EvalQuestion {
    pub category: &'static str,
    pub query: String,
    /// Expected substring in a top-5 hit (empty for negatives).
    pub expected: String,
}

#[derive(Clone, Debug, Default)]
pub struct CategoryScore {
    pub total: usize,
    pub passed: usize,
}

#[derive(Clone, Debug)]
pub struct BudgetScore {
    pub budget: usize,
    pub questions: usize,
    pub answered: usize,
    pub citation_verified_pct: f64,
    pub median_saved_pct: f64,
}

#[derive(Clone, Debug)]
pub struct EvalReport {
    pub total: usize,
    pub passed: usize,
    pub per_category: Vec<(String, CategoryScore)>,
    pub failures: Vec<String>,
    pub budgets: Vec<BudgetScore>,
    pub corpus_documents: usize,
    pub corpus_chunks: usize,
}

/// (doc word, paraphrase query word) — distinct concept groups so a
/// synonym-only query has exactly one right home.
const PAIRS: &[(&str, &str)] = &[
    ("watering", "irrigation"), ("rent", "lease"), ("exam", "viva"),
    ("car", "vehicle"), ("homework", "assignment"), ("lecture", "lesson"),
    ("summary", "revision"), ("program", "script"), ("bug", "crash"),
    ("speed", "latency"), ("price", "cost"), ("purchase", "order"),
    ("photo", "picture"), ("movie", "film"), ("novel", "chapter"),
    ("borrow", "lend"), ("schedule", "timetable"), ("database", "sql"),
    ("packet", "protocol"), ("privacy", "security"), ("model", "agent"),
    ("prompt", "token"), ("document", "folder"), ("lookup", "retrieval"),
    ("campus", "semester"), ("professor", "instructor"), ("student", "pupil"),
    ("doctor", "medicine"), ("meal", "recipe"), ("flight", "hotel"),
    ("song", "album"), ("job", "career"), ("garden", "soil"),
    ("marks", "gpa"), ("hostel", "dorm"), ("bus", "route"),
    ("mobile", "android"), ("laptop", "desktop"), ("wifi", "website"),
    ("meeting", "discussion"),
];

/// Roman-Urdu / Urdu query → English doc word that must exist in PAIRS
/// corpus (or added docs below).
const MULTILINGUAL: &[(&str, &str)] = &[
    ("imtihan ki tayyari", "exam"), ("امتحان", "exam"),
    ("kitab parhna", "novel"), ("ustad ne kaha", "professor"),
    ("kiraya kitna hai", "rent"), ("pani kab milega", "watering"),
    ("safar ka plan", "flight"), ("gaari kharab hai", "car"),
    ("nokri ki talash", "job"), ("sehat ka khayal", "doctor"),
    ("bagh mein poda", "garden"), ("paisa khatam", "price"),
    ("sawal imtihan ka hai", "exam"), ("jawab revision mein hai", "summary"),
    ("waqt ki qadar", "schedule"), ("bijli ka bill", "price"),
    ("parhai mein dil", "summary"), ("ghar ka kiraya", "rent"),
    ("bazaar jana hai", "purchase"), ("khana kha liya", "meal"),
    ("barish ho rahi hai", "watering"), ("kamra saaf karo", "hostel"),
    ("talib ilm", "student"), ("jamia ka campus", "campus"),
    ("tankhwah kab aye gi", "price"), ("dukaan band hai", "purchase"),
    ("dawai waqt par", "doctor"), ("mitti mein poda", "garden"),
    ("کتاب", "novel"), ("پانی", "watering"),
];

const NEGATIVES: &[&str] = &[
    "quantum banana submarine", "volcano penguin orchestra",
    "spaceship cheese factory", "underwater bicycle championship",
    "invisible elephant parade", "chocolate helicopter engine",
    "moonlight cactus festival", "robotic giraffe ballet",
    "crystal dragon volcano", "submarine banana quantum",
    "penguin spaceship cheese", "elephant orchestra invisible",
    "bicycle moonlight cactus", "helicopter chocolate crystal",
    "giraffe robotic festival", "dragon underwater parade",
    "cheese volcano penguin", "orchestra spaceship banana",
    "cactus elephant moonlight", "factory giraffe robotic",
    "parade crystal dragon", "ballet submarine cheese",
    "festival penguin volcano", "engine invisible elephant",
    "championship chocolate helicopter", "quantum cactus giraffe",
    "banana robotic orchestra", "submarine crystal cheese",
    "volcano invisible bicycle", "penguin moonlight factory",
];

pub fn build_eval_corpus() -> (Index, Vec<EvalQuestion>) {
    let mut idx = Index::new();
    let mut questions: Vec<EvalQuestion> = Vec::new();
    for (i, (doc_word, query_word)) in PAIRS.iter().enumerate() {
        let text = format!(
            "# Topic {i} {doc_word}\n\
             The {doc_word} record ZX{i:03} describes {doc_word} procedures in detail. \
             Staff review the {doc_word} file every week and note changes carefully. \
             Reference value VAL{i:03} belongs to this {doc_word} entry only.\n\n\
             | code | value |\n| --- | --- |\n| ROW{i:03} | {doc_word} |\n\n\
             def handler_{i}(request):\n    return process_{doc_word}(request)\n"
        );
        idx.add_text_document(&format!("topic{i}.md"), "markdown", &text);
        // exact identifier (40)
        questions.push(EvalQuestion {
            category: "exact",
            query: format!("ZX{i:03}"),
            expected: format!("ZX{i:03}"),
        });
        // paraphrase / synonym-only (40)
        questions.push(EvalQuestion {
            category: "paraphrase",
            query: query_word.to_string(),
            expected: doc_word.to_string(),
        });
    }
    // typo (20): drop a letter from the doc word
    for (i, (doc_word, _)) in PAIRS.iter().take(20).enumerate() {
        let typo: String = doc_word.chars().enumerate()
            .filter(|(pos, _)| *pos != doc_word.len() / 2)
            .map(|(_, c)| c)
            .collect();
        let _ = i;
        questions.push(EvalQuestion {
            category: "typo",
            query: typo,
            expected: doc_word.to_string(),
        });
    }
    // multilingual (30)
    for (query, doc_word) in MULTILINGUAL {
        questions.push(EvalQuestion {
            category: "multilingual",
            query: query.to_string(),
            expected: doc_word.to_string(),
        });
    }
    // table/code identifiers (20)
    for i in 0..20 {
        questions.push(EvalQuestion {
            category: "table-code",
            query: if i % 2 == 0 {
                format!("ROW{i:03}")
            } else {
                format!("handler_{i}")
            },
            expected: if i % 2 == 0 {
                format!("ROW{i:03}")
            } else {
                format!("handler_{i}")
            },
        });
    }
    // multi-term (20)
    for (i, (doc_word, _)) in PAIRS.iter().skip(20).take(20).enumerate() {
        questions.push(EvalQuestion {
            category: "multi-term",
            query: format!("{doc_word} VAL{:03} procedures", i + 20),
            expected: format!("VAL{:03}", i + 20),
        });
    }
    // negatives (30)
    for q in NEGATIVES {
        questions.push(EvalQuestion {
            category: "negative",
            query: q.to_string(),
            expected: String::new(),
        });
    }
    (idx, questions)
}

pub fn run_eval() -> EvalReport {
    let (idx, questions) = build_eval_corpus();
    run_eval_on(&idx, &questions)
}

pub fn run_eval_on(idx: &Index, questions: &[EvalQuestion]) -> EvalReport {
    let mut per: HashMap<&'static str, CategoryScore> = HashMap::new();
    let mut failures = Vec::new();
    let mut passed = 0usize;
    for q in questions {
        let entry = per.entry(q.category).or_default();
        entry.total += 1;
        let hits = idx.search_hits_top(&q.query, 5);
        let ok = if q.category == "negative" {
            // pass = no confident hit (top coverage below half the terms)
            hits.first().map(|h| h.coverage < 0.5).unwrap_or(true)
        } else {
            hits.iter().any(|h| {
                idx.chunks[h.chunk_index].text.to_ascii_lowercase()
                    .contains(&q.expected.to_ascii_lowercase())
            })
        };
        if ok {
            entry.passed += 1;
            passed += 1;
        } else {
            failures.push(format!("{}: {:?} -> {:?}", q.category, q.query, q.expected));
        }
    }
    let mut per_category: Vec<(String, CategoryScore)> =
        per.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    per_category.sort_by(|a, b| a.0.cmp(&b.0));

    // Answer-quality proxy: golden QA recall inside goal packages at
    // several budgets (exact/paraphrase/multi-term subset), citation
    // verification, token savings. Smaller budget = more reduction;
    // answered% is the quality side of the trade-off.
    let subset: Vec<&EvalQuestion> = questions.iter()
        .filter(|q| matches!(q.category, "exact" | "paraphrase" | "multi-term"))
        .collect();
    let mut budgets = Vec::new();
    for budget in [500usize, 2000, 8000] {
        let (mut answered, mut cit_total, mut cit_verified) = (0usize, 0usize, 0usize);
        let mut saved: Vec<f64> = Vec::new();
        for q in &subset {
            let r = idx.goal_with(&q.query, &GoalOptions {
                budget,
                model: "gpt-4o".into(),
                ..Default::default()
            });
            if r.evidence.iter().any(|e| {
                e.text.to_ascii_lowercase().contains(&q.expected.to_ascii_lowercase())
            }) {
                answered += 1;
            }
            cit_total += r.receipt.citations;
            cit_verified += r.receipt.citations_verified;
            saved.push(r.receipt.saved_pct);
        }
        saved.sort_by(|a, b| a.total_cmp(b));
        budgets.push(BudgetScore {
            budget,
            questions: subset.len(),
            answered,
            citation_verified_pct: if cit_total > 0 {
                cit_verified as f64 / cit_total as f64 * 100.0
            } else {
                0.0
            },
            median_saved_pct: saved.get(saved.len() / 2).copied().unwrap_or(0.0),
        });
    }

    EvalReport {
        total: questions.len(),
        passed,
        per_category,
        failures,
        budgets,
        corpus_documents: idx.documents.len(),
        corpus_chunks: idx.chunks.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eval_200_questions() {
        let report = run_eval();
        assert_eq!(report.total, 200, "categories: {:?}", report.per_category);
        for (cat, score) in &report.per_category {
            // every category must be meaningfully above chance; exact
            // identifiers and negatives near-perfect
            let rate = score.passed as f64 / score.total as f64;
            assert!(rate >= 0.7, "{cat} recall {}/{} failures: {:?}",
                score.passed, score.total, report.failures);
        }
        assert!(report.passed >= 170, "passed {}/200 failures: {:?}",
            report.passed, report.failures);
        for b in &report.budgets {
            assert!(b.citation_verified_pct >= 99.0);
            assert!(b.answered as f64 / b.questions as f64 >= 0.8,
                "budget {} answered {}/{}", b.budget, b.answered, b.questions);
        }
    }
}
