//! Deterministic 302-question eval harness (plan §5.4/§24):
//! 200 generated + 48 (9.1) + 54 (10.0) hand-written realistic questions.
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


/// Hand-written realistic documents + questions (9.1). Unlike the
/// generated set above, these read like a student's actual files and
/// questions — paraphrase, Roman Urdu, and specific-fact lookup.
/// Still authored by us, so EVAL.md labels them hand-written, not
/// independent human-labelled.
const HUMAN_DOCS: &[(&str, &str)] = &[
    ("hostel-rules.md", "# Hostel Rules\nGuests must leave by 10 pm. The warden checks rooms every Friday. Mess charges are Rs 8500 per month, payable before the 5th. Quiet hours start at midnight during exams. Laundry tokens cost Rs 50 each from the caretaker office."),
    ("calculus-notes.md", "# Calculus Revision\nThe derivative of sin x is cos x. For integration by parts remember LIATE order. The integral of 1/x is ln|x| plus C. Limits at infinity: divide numerator and denominator by the highest power. Taylor series for e^x converges for all real x."),
    ("fees-notice.md", "# Semester Fees\nTuition fee for spring is Rs 124000. The challan deadline is 15 January; late payment adds a Rs 5000 surcharge. Merit scholarship holders pay half tuition. Fee vouchers are generated on the student portal under Finance."),
    ("library-guide.md", "# Library Guide\nUndergraduates may borrow four books for fourteen days. Overdue fines are Rs 20 per day per book. Reference books cannot leave the reading room. Renewals are allowed twice if nobody has reserved the title."),
    ("transport.md", "# Getting Around\nThe university bus leaves the main gate at 7:40 am and returns at 5:15 pm. A monthly transport pass costs Rs 3000. The nearest metro station is a twelve minute walk from campus."),
    ("programming.md", "# Programming Fundamentals\nA loop repeats a block while its condition holds. Arrays store elements at zero-based indexes. Recursion needs a base case or the stack overflows. Pointers hold memory addresses; dereferencing reads the stored value."),
    ("physics-lab.md", "# Physics Lab\nThe pendulum period depends on length and gravity, not mass. Vernier calipers measure to 0.01 cm. In the optics bench experiment, focal length is found from 1/f = 1/v + 1/u. Always record zero error before measuring."),
    ("chemistry.md", "# Chemistry Notes\nTitration endpoint is where the indicator changes colour permanently. Molarity is moles of solute per litre of solution. Acids donate protons; bases accept them. The pH scale runs from 0 to 14 at room temperature."),
    ("garden-diary.md", "# Garden Diary\nTomatoes need full sun and watering every second day in summer. Compost should be turned weekly. Basil grows well beside tomatoes. The watering schedule changes in winter: twice a week is enough."),
    ("budget-plan.md", "# Monthly Budget\nRent share is Rs 12000. Food and mess come to about Rs 15000. Transport pass Rs 3000, phone package Rs 800, and printing roughly Rs 600. Savings target is Rs 5000 from the stipend."),
    ("health-clinic.md", "# Campus Clinic\nThe clinic opens at 9 am and closes at 4 pm on weekdays. Students need their university card for free consultation. The doctor visits on Tuesday and Thursday afternoons. Emergency cases go to the city hospital."),
    ("exam-timetable.md", "# Final Exam Timetable\nCalculus final is on Monday at 9 am in Hall B. Programming lab viva follows on Wednesday. Physics theory paper is Friday afternoon. Bring your admit card and university ID to every exam."),
];

const HUMAN_QUESTIONS: &[(&str, &str)] = &[
    ("when do guests have to leave the hostel", "10 pm"),
    ("mess charges kitne hain", "8500"),
    ("derivative of sin x", "cos x"),
    ("integration by parts order", "LIATE"),
    ("challan deadline kab hai", "15 January"),
    ("late fee surcharge", "5000"),
    ("how many books can I borrow", "four books"),
    ("overdue fine per day", "Rs 20"),
    ("university bus timing", "7:40"),
    ("transport pass price", "3000"),
    ("recursion base case stack", "base case"),
    ("array indexes start at", "zero-based"),
    ("pendulum period depends on", "length and gravity"),
    ("vernier calipers precision", "0.01 cm"),
    ("titration endpoint indicator", "changes colour"),
    ("molarity definition moles", "per litre"),
    ("tomatoes watering summer", "every second day"),
    ("compost turn weekly", "turned weekly"),
    ("rent share monthly budget", "12000"),
    ("savings target stipend", "5000"),
    ("clinic doctor days", "Tuesday and Thursday"),
    ("calculus final hall", "Hall B"),
    ("waqt ki qadar exam schedule", "Hall B"),
    ("imtihan kab hai calculus", "Monday"),
    ("kitab kitne din borrow", "fourteen days"),
    ("bijli ka bill hostel", "Mess charges"),
    ("parhai calculus derivative", "cos x"),
    ("ghar ka kiraya budget", "12000"),
    ("sehat clinic doctor", "clinic"),
    ("safar bus pass", "transport pass"),
    ("quiet hours exams hostel", "midnight"),
    ("scholarship half tuition", "Merit scholarship"),
    ("renewals reserved title library", "twice"),
    ("metro station walk campus", "twelve minute"),
    ("pointers memory addresses", "dereferencing"),
    ("optics focal length formula", "1/f"),
    ("acids donate protons", "bases accept"),
    ("basil beside tomatoes", "Basil"),
    ("phone package budget", "800"),
    ("emergency hospital clinic", "city hospital"),
    ("admit card exam id", "admit card"),
    ("laundry tokens caretaker", "Rs 50"),
    ("taylor series e^x converges", "all real x"),
    ("fee voucher student portal finance", "Finance"),
    ("reading room reference books", "Reference books"),
    ("loop condition repeats block", "loop"),
    ("zero error measuring physics", "zero error"),
    ("pH scale room temperature", "0 to 14"),
];


/// 10.0 hand-written expansion: 10 more documents (incl. Urdu
/// script and mixed-script) + 54 questions. Authored by us, like
/// the 9.1 set — hand-written, not independent human labelling.
const HUMAN_DOCS_10: &[(&str, &str)] = &[
    ("urdu-exam.md", "# امتحان کی تیاری\nامتحان پیر کو صبح نو بجے ہال بی میں ہے۔ فیس کی آخری تاریخ پندرہ جنوری ہے۔ کتاب لائبریری سے چودہ دن کے لیے ملتی ہے۔ ہاسٹل کا کرایہ بارہ ہزار روپے ہے۔"),
    ("urdu-hostel.md", "# ہاسٹل کے اصول\nمہمان رات دس بجے تک جا سکتے ہیں۔ میس کے charges آٹھ ہزار پانچ سو روپے ماہانہ ہیں۔ وارڈن جمعہ کو کمرے چیک کرتا ہے۔"),
    ("mixed-notes.md", "# Mixed Notes\nCalculus ka imtihan Monday ko hai, tayyari ke liye LIATE order yaad rakho. Library se kitab fourteen days ke liye milti hai. Fees ki aakhri tareekh 15 January hai."),
    ("vault-guide.md", "# Shared Vaults\nA vault bundle can be encrypted with a passphrase using ChaCha20 and HMAC. Viewer role can search and build goal packages but cannot re-export. Editor can re-export. Admin can change roles. Imported documents carry injection labels."),
    ("support-guide.md", "# Support Queue\nComplaints are redacted locally before export. Crash and data-loss reports get urgent priority. The local queue deduplicates by content hash. Nothing is transmitted until the user sends the bundle."),
    ("image-guide.md", "# Image Planning\nVision token estimates differ per model family and are labelled estimates. Resizing the long side to 1568 pixels keeps diagram text readable. OCR text usually costs far fewer tokens than sending the image."),
    ("diagram-arch.md", "# Architecture Diagram\nClient connects to API Gateway. API Gateway connects to Database and to the job Queue. Workers read from the Queue and write results to Storage."),
    ("pack-guide.md", "# Language Packs\nThe multilingual pack keeps Latin and Arabic-Urdu script tokens and prunes the rest of the vocabulary. The English MiniLM pack is 23.3 MB. Packs are optional and hash-verified on install. Core works offline without any pack."),
    ("budget-receipt.md", "# Proof Receipt\nThe receipt shows tokens used, citations verified, secrets masked in the included evidence, and what was left out with reasons. Confidence comes from goal-term coverage. A ceiling is not a target."),
    ("android-guide.md", "# Android\nThe Android app requests zero permissions. Share a file to Foldmark to convert it. The quick-goal widget uses the last vault. Everything runs on the phone."),
];

const HUMAN_QUESTIONS_10: &[(&str, &str)] = &[
    ("امتحان کب ہے", "پیر"),
    ("فیس کی آخری تاریخ", "پندرہ جنوری"),
    ("کتاب کتنے دن کے لیے ملتی ہے", "چودہ دن"),
    ("ہاسٹل کا کرایہ کتنا ہے", "بارہ ہزار"),
    ("مہمان کب تک جا سکتے ہیں", "دس بجے"),
    ("وارڈن کب چیک کرتا ہے", "جمعہ"),
    ("exam preparation fees deadline", "پندرہ جنوری"),
    ("library book borrow days urdu", "چودہ دن"),
    ("hostel rent urdu notes", "بارہ ہزار"),
    ("calculus imtihan tayyari LIATE", "LIATE"),
    ("fees aakhri tareekh january", "15 January"),
    ("kitab fourteen days library", "fourteen days"),
    ("vault passphrase encryption ChaCha20", "ChaCha20"),
    ("viewer role re-export vault", "cannot re-export"),
    ("editor admin change roles vault", "Admin can change roles"),
    ("imported documents injection labels", "injection labels"),
    ("support complaints redacted locally", "redacted locally"),
    ("crash data loss urgent priority support", "urgent priority"),
    ("support queue deduplicates content hash", "content hash"),
    ("vision token estimates model family", "labelled estimates"),
    ("resize long side 1568 diagram text", "1568"),
    ("ocr text cheaper than image tokens", "far fewer tokens"),
    ("architecture client api gateway database", "API Gateway"),
    ("workers queue storage diagram", "Workers read from the Queue"),
    ("multilingual pack prunes vocabulary scripts", "prunes the rest"),
    ("english minilm pack size 23.3", "23.3 MB"),
    ("packs optional hash verified install", "hash-verified"),
    ("core works offline without pack", "without any pack"),
    ("proof receipt citations verified masked", "citations verified"),
    ("confidence goal term coverage receipt", "goal-term coverage"),
    ("budget ceiling not a target", "ceiling is not a target"),
    ("android zero permissions share file", "zero permissions"),
    ("quick goal widget last vault android", "quick-goal widget"),
    ("shikayat support queue redacted", "redacted locally"),
    ("madad vault passphrase", "passphrase"),
    ("tasveer image resize tokens", "1568"),
    ("diagram gateway queue workers", "job Queue"),
    ("pack urdu english scripts tokens", "Arabic-Urdu"),
    ("receipt left out reasons omitted", "left out with reasons"),
    ("secrets masked included evidence receipt", "included evidence"),
    ("vault viewer search goal packages", "search and build goal"),
    ("support bundle user sends transmitted", "Nothing is transmitted"),
    ("image ocr tesseract text cost", "OCR text"),
    ("android share convert file phone", "Share a file"),
    ("امتحان ہال بی صبح", "ہال بی"),
    ("میس charges ماہانہ", "آٹھ ہزار"),
    ("لائبریری کتاب دن", "چودہ دن"),
    ("ہاسٹل مہمان رات", "دس بجے"),
    ("quantum vault banana", "ChaCha20"),
    ("nonexistent zebra telescope", ""),
    ("underwater vault submarine", "vault"),
    ("exam hall monday morning urdu", "ہال بی"),
    ("fees january deadline mixed notes", "15 January"),
    ("gateway database storage architecture", "Database"),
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
    // hand-written realistic docs + questions (48)
    for (name, text) in HUMAN_DOCS {
        idx.add_text_document(name, "markdown", text);
    }
    for (query, expected) in HUMAN_QUESTIONS {
        questions.push(EvalQuestion {
            category: "human-style",
            query: query.to_string(),
            expected: expected.to_string(),
        });
    }
    // 10.0 hand-written expansion (54; one is a hard negative)
    for (name, text) in HUMAN_DOCS_10 {
        idx.add_text_document(name, "markdown", text);
    }
    for (query, expected) in HUMAN_QUESTIONS_10 {
        questions.push(EvalQuestion {
            category: if expected.is_empty() { "negative" } else { "human-style" },
            query: query.to_string(),
            expected: expected.to_string(),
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
        assert_eq!(report.total, 302, "categories: {:?}", report.per_category);
        for (cat, score) in &report.per_category {
            // every category must be meaningfully above chance; exact
            // identifiers and negatives near-perfect
            let rate = score.passed as f64 / score.total as f64;
            assert!(rate >= 0.7, "{cat} recall {}/{} failures: {:?}",
                score.passed, score.total, report.failures);
        }
        assert!(report.passed >= 270, "passed {}/302 failures: {:?}",
            report.passed, report.failures);
        for b in &report.budgets {
            assert!(b.citation_verified_pct >= 99.0);
            assert!(b.answered as f64 / b.questions as f64 >= 0.8,
                "budget {} answered {}/{}", b.budget, b.answered, b.questions);
        }
    }
}
