//! The requests that the page sends, answered natively.

use edge_web::api::Engine;
use serde_json::{Value, json};

const TREND: &str = "strategy \"Trend\"\nsignal (close / lag(close, 252) - 1) / std(returns(close), 63)\nportfolio {\n  volatility 10%\n}";

fn call(engine: &mut Engine, request: Value) -> Result<Value, String> {
    let answer: Value =
        serde_json::from_str(&engine.answer(request.to_string().as_bytes())).expect("valid JSON");
    match &answer["error"] {
        Value::Null => Ok(answer["ok"].clone()),
        e => Err(e.as_str().expect("a message").into()),
    }
}

fn opened() -> Engine {
    let mut e = Engine::default();
    let text = include_str!("../../../data/macro/macro.csv");
    let answer = call(
        &mut e,
        json!({ "op": "open", "key": "m", "origin": { "kind": "macro" }, "text": text }),
    );
    assert_eq!(answer.unwrap()["quality"]["assets"].as_array().unwrap().len(), 20);
    e
}

#[test]
fn every_view_gets_its_data() {
    let e = &mut opened();
    let x = call(e, json!({ "op": "explore", "key": "m", "asset": 12 })).unwrap();
    assert!(x["kurtosis"].as_f64().unwrap() > 5.0 && x["tail"]["shape"].as_f64().unwrap() > 0.0);
    for kind in ["correlation", "pairs", "leads", "features", "factors", "formula"] {
        let r = call(e, json!({ "op": "relations", "key": "m", "kind": kind })).unwrap();
        assert!(!r.is_null(), "{kind}");
    }
    let pair = call(e, json!({ "op": "pair", "key": "m", "a": "WTI", "b": "BRENT" })).unwrap();
    assert_eq!(pair["copulas"].as_array().unwrap().len(), 3);
    let c = call(e, json!({ "op": "compile", "key": "m", "source": TREND })).unwrap();
    assert_eq!(c["program"]["warmup"], 252);
    let c = call(e, json!({ "op": "compile", "key": "m", "source": "signal clsoe" })).unwrap();
    assert!(c["program"].is_null() && c["diagnostics"][0]["hint"] == "Did you mean \"close\"?");
    let p =
        call(e, json!({ "op": "preview", "key": "m", "source": TREND, "attempts": 40 })).unwrap();
    assert_eq!(p["days"].as_array().unwrap().len(), p["equity"].as_array().unwrap().len());
    assert!(p["luck"]["hurdle"].as_f64().unwrap() > 0.3);
    assert!(p["later"].is_null(), "dragging must not reveal the locked years");
    let w = call(e, json!({ "op": "walkForward", "key": "m", "source": TREND })).unwrap();
    assert!(w["folds"].as_array().unwrap().len() >= 7);
    let l = call(e, json!({ "op": "language" })).unwrap();
    assert_eq!(l["functions"].as_array().unwrap().len(), 26);
}

#[test]
fn experiments_from_start_to_finish() {
    let e = &mut opened();
    let test = json!({ "op": "test", "key": "m", "source": TREND, "seed": 1, "past": { "attempts": 3, "opened": [] }, "created": "2026-01-01" });
    let a = call(e, test).unwrap();
    assert_eq!(
        (a["attempts"].as_u64(), a["result"]["verdict"].as_str()),
        (Some(4), Some("rejected"))
    );

    let options = json!({ "budget": 60, "population": 20, "seed": 2 });
    call(e, json!({ "op": "searchStart", "key": "m", "options": options })).unwrap();
    let mut seen = 0;
    loop {
        let step = call(e, json!({ "op": "searchStep", "key": "m" })).unwrap();
        seen += step["fresh"].as_array().unwrap().len();
        if step["more"] == false {
            assert_eq!(step["again"], json!([5, 5]));
            break;
        }
    }
    assert_eq!(seen, 60);
    let stopped = call(e, json!({ "op": "searchStop", "key": "m", "created": "" })).unwrap();
    assert_eq!((&stopped["attempts"], &stopped["opened"]), (&json!(60), &Value::Null));
    let finish = json!({ "op": "searchFinish", "key": "m", "seed": 2, "past": { "attempts": 0, "opened": [] }, "created": "", "choice": 0 });
    let b = call(e, finish).unwrap()["experiment"].clone();
    assert_eq!(b["search"]["trials"].as_array().unwrap().len(), 60);

    for x in [&a, &b] {
        let again = call(e, json!({ "op": "rerun", "key": "m", "experiment": x })).unwrap();
        assert_eq!(again["same"], true);
        let html = call(e, json!({ "op": "report", "experiment": x })).unwrap();
        assert!(html.as_str().unwrap().contains("</html>"));
        let copy = call(e, json!({ "op": "read", "text": x.to_string() })).unwrap();
        assert_eq!(&copy, x);
    }
    let r = &a["result"];
    let locked = r["range"]["locked"].as_u64().unwrap() - r["range"]["start"].as_u64().unwrap();
    let s = json!({ "op": "series", "returns": r["returns"], "days": r["days"], "locked": locked, "seed": 1 });
    assert_eq!(call(e, s).unwrap()["monteCarlo"]["paths"], 500);

    let series: Vec<Value> = [&a, &b]
        .iter()
        .map(|x| json!({ "name": x["name"], "days": x["result"]["days"], "returns": x["result"]["returns"] }))
        .collect();
    let c = call(e, json!({ "op": "allocate", "series": series, "drawdownLimit": 0.2 })).unwrap();
    assert_eq!(c["methods"].as_array().unwrap().len(), 6);

    let entries: Vec<Value> = [&a, &a, &b]
        .iter()
        .map(|x| call(e, json!({ "op": "entry", "experiment": x })).unwrap())
        .collect();
    let past = call(e, json!({ "op": "past", "entries": entries, "market": "macro" })).unwrap();
    assert_eq!(past["attempts"], 61);
    assert_eq!(past["opened"].as_array().unwrap().len(), 2);
}

#[test]
fn problems_are_answered_and_not_thrown() {
    let e = &mut opened();
    for (request, message) in [
        (json!({ "op": "nonsense" }), "not valid"),
        (json!({ "op": "explore", "key": "gone", "asset": 0 }), "not open"),
        (json!({ "op": "explore", "key": "m", "asset": 99 }), "not in the dataset"),
        (
            json!({ "op": "preview", "key": "m", "source": "signal close", "attempts": 1 }),
            "cannot be compared",
        ),
        (json!({ "op": "searchStep", "key": "m" }), "No search"),
        (json!({ "op": "read", "text": "{}" }), "not an Edge experiment"),
        (json!({ "op": "allocate", "series": [], "drawdownLimit": null }), "at least two"),
        (json!({ "op": "race", "key": "m", "source": TREND }), "could not start"),
        (
            json!({ "op": "open", "key": "x", "origin": { "kind": "import", "name": "f" }, "text": "a" }),
            "header",
        ),
    ] {
        let error = call(e, request).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}
