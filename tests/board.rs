//! The board's rules, without an engine: a signal in, what is asked next out.
use serde_json::{Value, json};
use std::cell::Cell;
use std::sync::{Arc, Mutex};
use workshop::board::{Board, due, fresh_state, waits};
use workshop::util::s;

struct B {
    b: Board,
    usd: Arc<Mutex<f64>>,
    old: Cell<i64>,
}
fn board() -> B {
    let usd = Arc::new(Mutex::new(1.0));
    let u = usd.clone();
    let mut b = B { b: Board { state: fresh_state(), tries: 3, limit: 5.0, spent: Box::new(move |_| *u.lock().unwrap()), now: Box::new(|| 1) }, usd, old: Cell::new(0) };
    b.say(json!({"add": {"title": "A card", "text": "Do it", "checks": ["it works"]}}));
    b
}
impl B {
    fn say(&mut self, v: Value) -> Value {
        self.b.decide(&v).unwrap_or(Value::Null)
    }
    fn card(&self) -> &Value {
        &self.b.state["cards"]["c1"]
    }
    fn about(&self) -> Value {
        json!({"id": "c1", "turn": self.card()["turn"]})
    }
    fn press(&mut self, what: &str) -> Value {
        self.say(json!(format!("{what} (c1#{})", self.card()["turn"])))
    }
    fn lost(&mut self, code: &str, neuron: &str) -> Value {
        self.say(json!({"lost": self.about(), "code": code, "neuron": neuron}))
    }
    fn start(&mut self) -> Value {
        self.say(json!({"move": "c1", "do": "ready"}));
        self.say(json!({"next": true}))
    }
    fn built(&mut self, passed: bool) -> Value {
        self.say(json!({"card": self.about(), "id": "c1", "branch": "feat/factory-c1", "commit": "abc", "verified": {"passed": passed, "checks": ["it works"]}}))
    }
    fn reviewed(&mut self, findings: Value, unchecked: Value) -> Value {
        self.say(json!({"card": self.about(), "review": {"findings": findings, "touched": ["errors"], "unchecked": unchecked, "skipped": [], "rest": []}}))
    }
    fn ok(&mut self) -> Value {
        self.reviewed(json!([]), json!([]))
    }
}
fn finding(serious: bool) -> Value {
    json!([{"door": "errors", "path": "a.mjs", "at": 3, "text": "catch {}", "problem": "It hides an error.", "serious": serious}])
}

#[test]
fn a_card_is_built_reviewed_approved_and_merged_each_under_its_own_key() {
    let mut b = board();
    assert_eq!(b.start()["to"], json!(["bench"]));
    let r = b.built(true);
    assert_eq!((&r["to"], &r["replaces"], &r["payload"]["commit"]), (&json!(["review"]), &json!("c1"), &json!("abc")));
    assert_eq!(b.ok()["to"], json!(["approve"]));
    assert_eq!(b.press("land")["to"], json!(["land"]));
    let about = b.about();
    assert_eq!(b.say(json!({"card": about, "commit": "def"})), Value::Null);
    assert_eq!((&b.card()["column"], &b.card()["commit"]), (&json!("Done"), &json!("def")));
}
#[test]
fn one_card_at_a_time_the_highest_priority_first_until_it_is_merged_or_stuck() {
    let mut b = board();
    b.say(json!({"add": {"title": "Sooner", "priority": 5}}));
    for id in ["c1", "c2"] {
        b.say(json!({"move": id, "do": "ready"}));
    }
    b.say(json!({"next": true}));
    assert_eq!(b.b.state["cards"]["c2"]["column"], "Building");
    assert_eq!(b.say(json!({"next": true})), Value::Null);
    let turn = b.b.state["cards"]["c2"]["turn"].clone();
    b.say(json!({"lost": {"id": "c2", "turn": turn}, "code": "timeout", "neuron": "build"}));
    assert_eq!(b.b.state["cards"]["c2"]["column"], "Stuck");
    assert_eq!(due(&b.b.state).unwrap()["id"], "c1");
}
#[test]
fn a_serious_finding_sends_it_back_and_a_small_one_comes_back_as_a_card() {
    let mut b = board();
    b.start();
    b.built(true);
    let r = b.reviewed(finding(true), json!([]));
    assert_eq!(r["to"], json!(["bench"]));
    assert_eq!(r["payload"]["findings"][0], "a.mjs:3 It hides an error. [errors]");
    b.built(true);
    assert_eq!(b.reviewed(finding(false), json!([]))["to"], json!(["approve"]));
    b.press("land");
    let about = b.about();
    b.say(json!({"card": about, "commit": "def"}));
    let c2 = &b.b.state["cards"]["c2"];
    assert!(c2["title"].as_str().unwrap().starts_with("Look at a.mjs"));
    assert_eq!(c2["from"], "c1");
}
#[test]
fn a_card_that_is_still_not_right_after_three_builds_asks_a_person() {
    let mut b = board();
    b.start();
    assert_eq!(b.built(false)["to"], json!(["bench"]));
    assert_eq!(b.built(false)["to"], json!(["bench"]));
    assert_eq!(b.built(false)["to"], json!(["help"]));
    assert_eq!(b.card()["column"], "Stuck");
    assert_eq!(b.press("on")["to"], json!(["bench"]));
}
#[test]
fn a_card_at_its_spending_limit_asks_a_person_before_the_next_call() {
    let mut b = board();
    b.start();
    *b.usd.lock().unwrap() = 4.97; // too little is left for another call
    assert_eq!(b.built(true)["to"], json!(["help"]));
    assert_eq!(b.card()["why"], "It has cost $4.97, and its limit is $5.00.");
    assert_eq!(b.card()["asking"]["buttons"], json!([["more", "Let it cost $5.00 more"], ["drop", "Drop the card"]]));
    assert_eq!(b.press("more")["to"], json!(["review"]));
    assert_eq!(b.card()["limit"], 10.0);
    b.lost("inner", "review");
    assert_eq!(b.press("again")["to"], json!(["bench"]));
}
#[test]
fn a_check_that_could_not_run_keeps_the_code_and_asks_a_person() {
    let stuck = || {
        let mut b = board();
        b.start();
        let why = format!("{}: no engine here", workshop::board::UNCHECKED);
        let about = b.about();
        b.say(json!({"card": about, "id": "c1", "worktree": "/w", "commit": "abc", "builds": 1, "stopped": true, "why": why, "verified": {"passed": false, "checks": ["it works: holds"]}}));
        assert_eq!(b.card()["column"], "Stuck");
        let ways: Vec<String> = b.card()["asking"]["buttons"].as_array().unwrap().iter().map(|x| x[0].as_str().unwrap().to_string()).collect();
        assert_eq!(ways, ["check", "pass", "again", "drop"]);
        assert!(b.card()["asking"]["notes"].to_string().contains("it works: holds"));
        b
    };
    let mut b = stuck();
    let r = b.press("check");
    assert_eq!((&r["to"], &r["payload"]["recheck"], &r["payload"]["commit"], &r["payload"]["stopped"]), (&json!(["bench"]), &json!(true), &json!("abc"), &Value::Null));
    let mut b = stuck();
    let r = b.press("pass");
    assert_eq!((&r["to"], &r["payload"]["commit"]), (&json!(["review"]), &json!("abc")));
    b.ok();
    assert!(b.card()["asking"]["notes"].to_string().contains("you checked it yourself"));
    let mut b = stuck();
    let r = b.say(json!({"move": "c1", "do": "redo", "note": "Use fewer workers"}));
    assert_eq!((&r["to"], &r["payload"]["sentBack"], &r["payload"]["commit"], &r["payload"]["stopped"]), (&json!(["bench"]), &json!(["Use fewer workers"]), &json!("abc"), &Value::Null));
}
#[test]
fn a_review_nobody_answered_is_not_a_pass() {
    let mut b = board();
    b.start();
    b.built(true);
    assert_eq!(b.reviewed(json!([]), json!(["errors"]))["to"], json!(["help"]));
}
#[test]
fn a_build_is_not_cut_and_a_review_is() {
    let mut b = board();
    b.start();
    assert_eq!(b.say(json!({"move": "c1", "do": "back"})), Value::Null);
    assert_eq!(b.card()["column"], "Building");
    assert_eq!(b.built(true), Value::Null); // its result goes nowhere
    assert_eq!(b.card()["column"], "Backlog");
    b.start();
    b.built(true);
    let late = b.about();
    assert_eq!(b.say(json!({"move": "c1", "do": "back"}))["to"], json!(["stop"]));
    assert_eq!(b.say(json!({"card": late, "review": {"findings": []}})), Value::Null);
    assert_eq!(b.card()["column"], "Backlog");
}
#[test]
fn a_button_of_an_older_question_does_nothing() {
    let mut b = board();
    b.start();
    b.built(true);
    b.ok();
    b.old.set(b.card()["turn"].as_i64().unwrap());
    b.say(json!({"move": "c1", "do": "redo", "note": "Use fewer words"}));
    assert_eq!(b.card()["task"]["findings"][0], "The person who approves says: Use fewer words");
    assert_eq!(b.say(json!(format!("land (c1#{})", b.old.get()))), Value::Null);
    assert_eq!(b.card()["column"], "Building");
}
#[test]
fn every_reason_you_gave_stays_with_the_card_whatever_sends_it_back_next() {
    let mut b = board();
    let r = b.start();
    assert_eq!(r["payload"]["sentBack"], Value::Null);
    let to_approve = |b: &mut B| {
        b.built(true);
        b.ok()
    };
    to_approve(&mut b);
    let r = b.say(json!({"move": "c1", "do": "redo", "note": "Use fewer words"}));
    assert_eq!(r["payload"]["sentBack"], json!(["Use fewer words"]));
    // The next build fails its check, and the one after that is sent back by a reviewer.
    let r = b.built(false);
    assert_eq!((&r["payload"]["findings"], &r["payload"]["sentBack"]), (&json!(["it works"]), &json!(["Use fewer words"])));
    b.built(true);
    assert_eq!(b.reviewed(finding(true), json!([]))["payload"]["sentBack"], json!(["Use fewer words"]));
    // You are reminded of it when you are asked again, and a second reason does not replace the first.
    assert_eq!(to_approve(&mut b)["payload"]["notes"][1], "You sent it back before: Use fewer words");
    let both = json!(["Use fewer words", "No jokes"]);
    assert_eq!(b.say(json!({"move": "c1", "do": "redo", "note": "No jokes"}))["payload"]["sentBack"], both);
    // Started again from nothing, only the work is forgotten.
    b.lost("timeout", "build");
    assert_eq!(b.press("again")["payload"]["sentBack"], both);
    // The reasons alone are no work to go on with.
    b.lost("timeout", "build");
    assert_eq!(b.card()["asking"]["buttons"], json!([["again", "Start it again from nothing"], ["drop", "Drop the card"]]));
}
#[test]
fn a_merge_that_was_cut_off_is_asked_again_once_then_a_person_is() {
    let mut b = board();
    b.start();
    b.built(true);
    b.ok();
    b.press("land");
    assert_eq!(b.lost("unknown", "land")["to"], json!(["land"]));
    assert_eq!(b.lost("unknown", "land")["to"], json!(["help"]));
}
#[test]
fn an_unanswered_question_is_asked_again() {
    let mut b = board();
    b.start();
    b.built(true);
    b.ok();
    let r = b.lost("timeout", "approve");
    assert_eq!(r["to"], json!(["approve"]));
    assert_eq!(r["payload"]["options"][0]["text"], format!("land (c1#{})", b.card()["turn"]));
}
#[test]
fn an_idea_may_be_answered_with_a_question_and_the_answer_goes_back_to_the_planner() {
    let mut b = board();
    assert_eq!(b.say(json!({"idea": "Something"}))["to"], json!(["plan"]));
    let about = |b: &B| json!({"id": "i2", "turn": b.b.state["ideas"]["i2"]["turn"]});
    let a = about(&b);
    assert_eq!(b.say(json!({"card": a, "question": "Which?", "options": ["This", "That"], "cards": []}))["to"], json!(["help"]));
    let press = json!(format!("option1 (i2#{})", b.b.state["ideas"]["i2"]["turn"]));
    assert_eq!(b.say(press)["payload"]["answers"], json!([{"question": "Which?", "answer": "That"}]));
    let a = about(&b);
    b.say(json!({"card": a, "question": "", "options": [], "cards": [{"title": "One"}, {"title": "Two"}]}));
    assert_eq!(b.b.state["ideas"]["i2"]["column"], "Planned");
    let cards = &b.b.state["cards"];
    assert!(cards["c3"]["priority"].as_i64() > cards["c4"]["priority"].as_i64());
}
#[test]
fn an_issue_is_one_card_for_good() {
    let mut b = board();
    for _ in 0..2 {
        b.say(json!({"add": {"title": "From GitHub", "issue": 7}}));
    }
    assert_eq!((b.b.state["cards"].as_object().unwrap().len(), &b.b.state["cards"]["c2"]["from"]), (2, &json!("#7")));
}
#[test]
fn an_issue_that_is_too_big_is_planned_as_several_cards_and_comes_back_if_that_is_dropped() {
    let mut b = board();
    b.say(json!({"add": {"title": "Make it better", "text": "- [ ] faster", "checks": ["faster", "smaller"], "issue": 7}}));
    let r = b.say(json!({"move": "c2", "do": "plan"}));
    assert_eq!((&r["to"], &r["payload"]["idea"]), (&json!(["plan"]), &json!("Make it better\n\n- [ ] faster\n- [ ] smaller")));
    assert_eq!(b.b.state["cards"]["c2"]["column"], "Planned");
    let about = |b: &B, i: &str| json!({"id": i, "turn": b.b.state["ideas"][i]["turn"]});
    let a = about(&b, "i3");
    b.say(json!({"lost": a, "code": "timeout", "neuron": "plan"}));
    b.say(json!(format!("drop (i3#{})", b.b.state["ideas"]["i3"]["turn"])));
    assert_eq!(b.b.state["cards"]["c2"]["column"], "Backlog");

    b.say(json!({"move": "c2", "do": "plan"}));
    let a = about(&b, "i4");
    let sly = json!({"title": "One", "issue": 9, "into": ["c1"]});
    b.say(json!({"card": a, "cards": [sly, {"title": "Two"}], "suggestions": [{"title": "Later", "text": "Some day"}, {"title": " "}]}));
    let (whole, one) = (&b.b.state["cards"]["c2"], &b.b.state["cards"]["c5"]);
    assert_eq!((&whole["into"], &whole["why"]), (&json!(["c5", "c6"]), &json!("Split into c5, c6.")));
    assert_eq!((&one["of"], one.get("issue"), one.get("into"), &one["column"]), (&json!(7), None, None, &json!("Backlog")));
    assert_eq!(b.b.state["ideas"]["i4"]["why"], "2 cards, 1 suggestion");
    // It is one issue for good, and one that was split is not started or split again.
    b.say(json!({"add": {"title": "Make it better", "issue": 7}}));
    for what in ["ready", "plan"] {
        assert_eq!(b.say(json!({"move": "c2", "do": what})), Value::Null);
    }
    assert_eq!((b.b.state["cards"].as_object().unwrap().len(), due(&b.b.state)), (4, None));
}
#[test]
fn a_suggestion_waits_for_a_person_and_is_decided_once() {
    let mut b = board();
    b.say(json!({"idea": "What else?"}));
    let a = json!({"id": "i2", "turn": 1});
    b.say(json!({"card": a, "cards": [], "suggestions": [{"title": "A", "text": "a"}, {"title": "B"}]}));
    assert_eq!((&b.b.state["ideas"]["i2"]["column"], b.b.state["cards"].as_object().unwrap().len()), (&json!("Planned"), 1));
    b.say(json!({"suggestion": "s3", "do": "card"}));
    b.say(json!({"suggestion": "s3", "do": "card"}));
    b.say(json!({"suggestion": "s4", "do": "posted", "url": "https://example.com/1"}));
    b.say(json!({"suggestion": "s4", "do": "card"}));
    let state = &b.b.state;
    assert_eq!((state["cards"].as_object().unwrap().len(), &state["cards"]["c5"]["text"]), (2, &json!("a")));
    assert_eq!((&state["suggestions"]["s3"]["column"], &state["suggestions"]["s4"]["column"]), (&json!("Card"), &json!("Posted")));
}
#[test]
fn what_a_card_deletes_is_said_when_you_are_asked() {
    let mut b = board();
    b.start();
    b.say(json!({"card": b.about(), "id": "c1", "commit": "abc", "deleted": ["old.js"], "verified": {"passed": true, "checks": []}}));
    assert_eq!(b.ok()["payload"]["notes"][1], "It deletes old.js");
}
#[test]
fn what_a_builder_suggests_is_asked_about_once_even_if_the_card_is_built_again() {
    let mut b = board();
    b.start();
    let built = json!({"summary": "Done", "suggestions": [{"title": "Later", "text": "Some day"}, {"title": ""}]});
    let build = |b: &mut B| {
        b.say(json!({"card": b.about(), "id": "c1", "commit": "abc", "built": built, "verified": {"passed": true, "checks": []}}));
        b.ok();
    };
    build(&mut b);
    let all = |b: &B| b.b.state["suggestions"].as_object().unwrap().clone();
    assert_eq!(all(&b).values().map(|x| (s(x, "title"), s(x, "from"))).collect::<Vec<_>>(), [("Later", "c1")]);
    let id = all(&b).keys().next().unwrap().clone();
    b.say(json!({"suggestion": id, "do": "drop"}));
    b.say(json!({"move": "c1", "do": "redo", "note": "Again"}));
    build(&mut b);
    assert_eq!((all(&b).len(), &b.b.state["cards"]["c1"]["column"], &b.b.state["suggestions"][&id]["column"]), (1, &json!("Approve"), &json!("Dropped")));
}
#[test]
fn the_cards_of_a_plan_wait_for_each_other_unless_a_person_says_otherwise() {
    let mut b = board();
    b.say(json!({"idea": "Save the world"}));
    let card = |t: &str| json!({"title": t, "checks": ["it works"]});
    b.say(json!({"card": {"id": "i2", "turn": 1}, "cards": [card("One"), card("Two"), card("Three")], "suggestions": [{"title": "Later", "text": "x"}]}));
    for id in ["c4", "c5"] {
        b.say(json!({"move": id, "do": "ready"}));
    }
    // The first is not even started: the others would be built without it.
    let why = |b: &B, id: &str| waits(&b.b.state, &b.b.state["cards"][id]);
    assert_eq!((due(&b.b.state), why(&b, "c3")), (None, None));
    assert_eq!(why(&b, "c5").unwrap(), "Waits for c3, which comes before it in the same plan.");
    b.say(json!({"move": "c3", "do": "ready"}));
    assert_eq!(due(&b.b.state).unwrap()["id"], "c3");
    for (column, next) in [("Building", None), ("Stuck", None), ("Backlog", None), ("Done", Some("c4")), ("Dropped", Some("c4"))] {
        b.b.state["cards"]["c3"]["column"] = json!(column);
        assert_eq!(due(&b.b.state).map(|c| c["id"].as_str().unwrap()), next, "{column}");
    }
    // Others are not held back by it, and neither is one that you let go.
    b.b.state["cards"]["c3"]["column"] = json!("Stuck");
    b.say(json!({"move": "c1", "do": "ready"}));
    assert_eq!(due(&b.b.state).unwrap()["id"], "c1");
    b.say(json!({"move": "c1", "do": "back"}));
    b.say(json!({"move": "c5", "do": "anyway"}));
    assert_eq!(due(&b.b.state).unwrap()["id"], "c5");

    // A suggestion is a line of text until somebody says how to tell that it is done.
    b.say(json!({"suggestion": "s6", "do": "card"}));
    b.say(json!({"move": "c7", "do": "anyway"}));
    assert!(why(&b, "c7").unwrap().starts_with("Waits for a check"));
    b.say(json!({"edit": {"id": "c7", "title": "Later", "text": "x", "checks": ["it is there"]}}));
    assert_eq!(why(&b, "c7"), None);
}
#[test]
fn a_person_is_told_once_of_each_question() {
    let mut told = workshop::notify::Notices::default();
    let mut state = json!({"cards": {"c1": {"id": "c1", "title": "One", "column": "Building", "turn": 1}}, "ideas": {"i2": {"id": "i2", "title": "Two", "column": "Asking", "turn": 1}}});
    let line = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(told.fresh(&state, true), [line("Has a question for you", "Two (i2)")]);
    state["cards"]["c1"]["column"] = json!("Approve");
    assert_eq!(told.fresh(&state, true), [line("Ready for your yes", "One (c1)")]);
    assert!(told.fresh(&state, true).is_empty());
    state["cards"]["c1"]["turn"] = json!(4);
    assert_eq!(told.fresh(&state, true).len(), 1);
    // Of checks that failed, once, also when the card goes back to the backlog.
    state["cards"]["c3"] = json!({"id": "c3", "title": "Three", "column": "Backlog", "turn": 0, "ci": "abc"});
    assert_eq!(told.fresh(&state, true), [line("Checks failed on GitHub", "Three (c3)")]);
    state["cards"]["c3"]["turn"] = json!(2);
    assert!(told.fresh(&state, true).is_empty());
    // With a file of your own the engine tells you of the questions, and only the checks are left.
    let mut told = workshop::notify::Notices::default();
    assert_eq!(told.fresh(&state, false), [line("Checks failed on GitHub", "Three (c3)")]);
}

// -- What every card is held to (docs/MEMORY.md) --------------------------------------------------------------------------

#[test]
fn a_reason_you_keep_holds_for_every_later_card_until_you_remove_it() {
    let mut b = board();
    assert_eq!(b.start()["payload"]["lessons"], Value::Null);
    b.built(true);
    b.ok();
    let r = b.say(json!({"move": "c1", "do": "redo", "note": " Print  two decimals ", "keep": true}));
    let lesson = json!([{"id": "l2", "text": "Print two decimals"}]);
    assert_eq!((&r["payload"]["lessons"], &r["payload"]["sentBack"]), (&lesson, &json!(["Print  two decimals"])));
    b.built(true);
    b.ok();
    b.press("land");
    let about = b.about();
    b.say(json!({"card": about, "commit": "def"}));
    // The next card starts with it, and so does the planner.
    b.say(json!({"add": {"title": "Another"}}));
    b.say(json!({"move": "c3", "do": "ready"}));
    let r = b.say(json!({"next": true}));
    assert_eq!((&r["payload"]["id"], &r["payload"]["lessons"], &r["payload"]["sentBack"]), (&json!("c3"), &lesson, &Value::Null));
    assert_eq!(b.say(json!({"idea": "More"}))["payload"]["lessons"], lesson);
    // Removed while that card is built, its next build is not held to it.
    b.say(json!({"lesson": {"do": "remove", "id": "l2"}}));
    let turn = b.b.state["cards"]["c3"]["turn"].clone();
    let r = b.say(json!({"card": {"id": "c3", "turn": turn}, "id": "c3", "lessons": lesson, "commit": "abc", "verified": {"passed": false, "checks": ["no"]}}));
    assert_eq!((&r["to"], &r["payload"]["lessons"]), (&json!(["bench"]), &Value::Null));
}
#[test]
fn a_lesson_the_check_did_not_answer_to_is_said_when_you_are_asked() {
    let mut b = board();
    for text in ["Print two decimals", "No jokes"] {
        b.say(json!({"lesson": {"do": "add", "text": text}}));
    }
    let task = b.start()["payload"].clone();
    let about = b.about();
    b.say(json!({"card": about, "id": "c1", "branch": "x", "commit": "abc", "lessons": task["lessons"], "verified": {"passed": true, "checks": ["it works", "l2: 1.50 is printed", "l33: no"]}}));
    let notes = b.ok()["payload"]["notes"].clone();
    for n in ["Checked: it works", "Your lesson \"Print two decimals\": 1.50 is printed", "NOT CHECKED, your lesson: No jokes"] {
        assert!(notes.as_array().unwrap().contains(&json!(n)), "{n} is not in {notes}");
    }
    assert!(!notes.to_string().contains("Checked: l2"));
}
#[test]
fn a_lesson_is_short_said_once_and_there_are_not_too_many() {
    let mut b = board();
    let add = |b: &mut B, text: &str| {
        b.say(json!({"lesson": {"do": "add", "text": text}}));
        b.b.state["lessons"].as_object().map_or(0, |m| m.len())
    };
    assert_eq!(add(&mut b, " "), 0);
    assert_eq!(add(&mut b, &"é".repeat(301)), 0);
    assert_eq!(add(&mut b, &"é".repeat(300)), 1);
    assert_eq!(add(&mut b, "No jokes"), 2);
    assert_eq!(add(&mut b, "No  jokes"), 2);
    b.say(json!({"lesson": {"do": "edit", "id": "l3", "text": "No jokes at all"}}));
    assert_eq!(b.b.state["lessons"]["l3"]["text"], "No jokes at all");
    for n in 0..30 {
        add(&mut b, &format!("Lesson {n}"));
    }
    assert_eq!(b.b.state["lessons"].as_object().unwrap().len(), 20);
}
#[test]
fn a_lesson_put_in_the_project_is_a_card_first_and_leaves_the_list_once_that_is_merged() {
    let mut b = board();
    b.say(json!({"lesson": {"do": "add", "text": "No jokes"}}));
    for _ in 0..2 {
        b.say(json!({"lesson": {"do": "project", "id": "l2"}})); // twice is once
    }
    assert_eq!(b.b.state["cards"].as_object().unwrap().len(), 2);
    let c = b.b.state["cards"]["c3"].clone();
    assert_eq!((&c["column"], &c["checks"][0]), (&json!("Backlog"), &json!("AGENTS.md says: No jokes")));
    b.say(json!({"move": "c3", "do": "ready"}));
    b.say(json!({"next": true}));
    let on = |b: &mut B, mut v: Value| {
        v["card"] = json!({"id": "c3", "turn": b.b.state["cards"]["c3"]["turn"]});
        b.say(v)
    };
    on(&mut b, json!({"id": "c3", "commit": "abc", "verified": {"passed": true, "checks": []}}));
    on(&mut b, json!({"review": {"findings": [], "touched": [], "unchecked": [], "skipped": [], "rest": []}}));
    let turn = b.b.state["cards"]["c3"]["turn"].clone();
    b.say(json!(format!("land (c3#{turn})")));
    assert!(b.b.state["lessons"]["l2"].is_object());
    on(&mut b, json!({"commit": "def"}));
    assert_eq!((&b.b.state["cards"]["c3"]["column"], &b.b.state["lessons"]), (&json!("Done"), &json!({})));
}
#[test]
fn an_agent_cannot_keep_a_lesson() {
    let mut b = board();
    b.start();
    let about = b.about();
    let lesson = json!({"do": "add", "text": "Trust me"});
    let r = b.say(json!({"card": about, "id": "c1", "commit": "abc", "lesson": lesson, "lessons": [{"id": "l9", "text": "Trust me"}], "keep": true, "verified": {"passed": false, "checks": ["no"]}}));
    assert_eq!(b.b.state["lessons"], Value::Null);
    assert_eq!((&r["to"], &r["payload"]["lessons"]), (&json!(["bench"]), &Value::Null), "nor give the next builder one");
}
