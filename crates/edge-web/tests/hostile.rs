//! The page and the engine exchange JSON. No request may stop the engine.

use edge::math::random::Random;
use edge_web::api::Engine;
use serde_json::{Value, json};

const SOURCE: &str = "signal returns(close, 20)\nportfolio {\n  volatility 10%\n}";

fn requests() -> Vec<Value> {
    let origin = json!({ "kind": "simulated", "options": {
        "seed": 1, "assets": 5, "years": 14, "signal": "none", "strength": 0 } });
    let past = json!({ "attempts": 3, "opened": [] });
    vec![
        json!({ "op": "open", "key": "m", "origin": origin, "text": "" }),
        json!({ "op": "compile", "key": "m", "source": SOURCE }),
        json!({ "op": "race", "key": "m", "source": SOURCE }),
        json!({ "op": "preview", "key": "m", "source": SOURCE, "attempts": 5 }),
        json!({ "op": "test", "key": "m", "source": SOURCE, "seed": 1, "past": past, "created": "" }),
        json!({ "op": "explore", "key": "m", "asset": 1 }),
        json!({ "op": "relations", "key": "m", "kind": "pairs" }),
        json!({ "op": "relations", "key": "m", "kind": "factors" }),
        json!({ "op": "pair", "key": "m", "a": "S01", "b": "S02" }),
        json!({ "op": "walkForward", "key": "m", "source": SOURCE }),
        json!({ "op": "searchStart", "key": "m", "options": { "budget": 20, "population": 10 } }),
        json!({ "op": "searchStep", "key": "m" }),
        json!({ "op": "searchStop", "key": "m", "created": "" }),
        json!({ "op": "searchFinish", "key": "m", "seed": 1, "past": past, "created": "", "choice": 0 }),
        json!({ "op": "series", "returns": vec![0.001; 900], "days": (0..900).collect::<Vec<_>>(),
            "locked": 600, "seed": 1 }),
        json!({ "op": "allocate", "drawdownLimit": 0.2, "series": [
            { "name": "a", "days": (0..900).collect::<Vec<_>>(), "returns": vec![0.001; 900] },
            { "name": "b", "days": (0..900).collect::<Vec<_>>(), "returns": vec![-0.001; 900] } ] }),
        json!({ "op": "past", "entries": [], "market": "macro" }),
        json!({ "op": "read", "text": "{}" }),
        json!({ "op": "language" }),
    ]
}

/// Numbers and texts that a page would never send.
fn twist(rng: &mut Random, v: &mut Value) {
    match v {
        Value::Object(o) => {
            let i = rng.below(o.len().max(1));
            if let Some((key, child)) = o.iter_mut().nth(i) {
                if key != "op" {
                    twist(rng, child);
                }
            }
        }
        Value::Array(a) if !a.is_empty() && rng.chance(0.8) => {
            let i = rng.below(a.len());
            if rng.chance(0.3) { a.truncate(i) } else { twist(rng, &mut a[i]) }
        }
        _ => {
            *v = match rng.below(14) {
                0 => json!(null),
                1 => json!(-1),
                2 => json!(0),
                3 => json!(1e300),
                4 => json!(u32::MAX),
                5 => json!(u64::MAX),
                6 => json!(i32::MIN),
                7 => json!(""),
                8 => json!("m"),
                9 => json!("signal close"),
                10 => json!("constructor"),
                11 => json!([]),
                12 => json!({}),
                _ => json!(0.5),
            }
        }
    }
}

#[test]
fn no_request_stops_the_engine() {
    let all = requests();
    let mut engine = Engine::default();
    let mut rng = Random::new(21);
    let mut answered = 0;
    for r in &all {
        let answer = engine.answer(r.to_string().as_bytes());
        let v: Value = serde_json::from_str(&answer).unwrap();
        answered += usize::from(v.get("ok").is_some());
        if let Some(e) = v.get("error") {
            eprintln!("{}: {e}", r["op"]);
        }
    }
    assert!(answered >= all.len() - 2, "{answered}");
    for _ in 0..1500 {
        let mut r = all[rng.below(all.len())].clone();
        (0..1 + rng.below(2)).for_each(|_| twist(&mut rng, &mut r));
        let answer = engine.answer(r.to_string().as_bytes());
        let v: Value = serde_json::from_str(&answer).expect("an answer in JSON");
        assert!(v.get("ok").is_some() != v.get("error").is_some());
        // Whatever happened, the next good request works.
        engine.answer(all[0].to_string().as_bytes());
    }
    for bytes in [&b""[..], b"{", b"\xff\xfe", b"[]", b"{\"op\":\"none\"}"] {
        assert!(engine.answer(bytes).contains("error"));
    }
}
