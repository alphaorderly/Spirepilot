use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs::File, io::BufReader, path::Path};

#[derive(Deserialize)]
struct Corpus {
    runs: Vec<Value>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    id: String,
    group: String,
    run: usize,
    screen: String,
    options: Vec<Value>,
    #[serde(default)]
    expected: Vec<String>,
}

#[derive(Default, serde::Serialize)]
struct Summary {
    cases: usize,
    labeled: usize,
    matched: usize,
    abstained: usize,
}

pub fn evaluate(path: &Path) -> Result<Value, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let corpus: Corpus =
        serde_json::from_reader(BufReader::new(file)).map_err(|e| e.to_string())?;
    let mut groups = BTreeMap::<String, Summary>::new();
    for case in &corpus.cases {
        let run = corpus
            .runs
            .get(case.run)
            .ok_or_else(|| format!("Unknown run in {}", case.id))?;
        let frame = json!({"protocol":1,"session":case.id,"seq":1,"run":run,
            "screen":case.screen,"options":case.options});
        let advice = crate::coach::replay_local(&frame, false)
            .ok_or_else(|| format!("No comparison for {}", case.id))?;
        let g = groups.entry(case.group.clone()).or_default();
        g.cases += 1;
        g.labeled += usize::from(!case.expected.is_empty());
        if let Some(key) = advice.choice {
            let chosen = case
                .options
                .iter()
                .find(|option| {
                    option
                        .get("key")
                        .or_else(|| option.get("id"))
                        .and_then(Value::as_str)
                        == Some(&key)
                        && option["enabled"] != false
                })
                .ok_or_else(|| format!("Unavailable choice in {}: {key}", case.id))?;
            g.matched += usize::from(case.expected.iter().any(|id| {
                chosen["id"]
                    .as_str()
                    .is_some_and(|x| x.eq_ignore_ascii_case(id))
            }));
        } else {
            g.abstained += 1;
        }
    }
    Ok(json!({"cases":corpus.cases.len(),"groups":groups}))
}
