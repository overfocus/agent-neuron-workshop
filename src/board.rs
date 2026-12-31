//! The rules of the workshop: what the board does with each signal. It answers with the next thing to ask, or with nothing.
//!
//!   - Every question about a card goes out under the card's id as its key, so a newer one ends a review or a question that
//!     is still open. A build and a merge are effects: they are never cut, so a wish to stop one waits until it is over.
//!   - A card has a `turn`, one more each time it is sent anywhere. An answer about an older turn is late, and is dropped.
//!   - One card at a time, from its build until it is merged or stuck. So each card starts from what the last one left.
use crate::purse::LEAST;
use crate::util::{array, dollars, head, s, texts};
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

const BUSY: [&str; 4] = ["Building", "Review", "Approve", "Landing"];
const MAX_CARDS: usize = 8;
const MAX_QUESTIONS: usize = 3;
const MAX_SUGGESTIONS: usize = 8;
pub const MAX_LESSONS: usize = 20;
/// The most characters of a lesson.
pub const LESSON: usize = 300;
static BUTTON: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\w+) \(([ci]\d+)#(\d+)\)$").unwrap());

type Out = Option<Value>;
type Buttons = Vec<(String, String)>;

fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}
fn line(v: &str, n: usize) -> String {
    head(v.trim(), n)
}
fn lines(v: &Value, n: usize) -> Vec<String> {
    v.as_array().into_iter().flatten().map(|x| line(&text(x), 400)).filter(|x| !x.is_empty()).take(n).collect()
}
fn number(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).unwrap_or(0)
}
fn is(v: &Value) -> bool {
    !matches!(v, Value::Null | Value::Bool(false)) && v != "" && v != 0
}
fn all<'a>(state: &'a Value, what: &str) -> impl Iterator<Item = &'a Value> {
    state[what].as_object().into_iter().flat_map(|m| m.values())
}
fn b(id: &str, label: &str) -> (String, String) {
    (id.into(), label.into())
}
fn says(f: &Value) -> String {
    format!("{}:{} {} [{}]", s(f, "path"), f["at"], s(f, "problem"), s(f, "door"))
}

pub fn fresh_state() -> Value {
    json!({"next": 1, "cards": {}, "ideas": {}})
}
/// Why a ready card is not started yet. The cards of one plan build on each other, so each waits for those before it, unless a
/// person says otherwise. And an agent's suggestion is one line until somebody says how to tell that it is done.
pub fn waits(state: &Value, c: &Value) -> Option<String> {
    let planned = s(c, "from").starts_with('i');
    if (planned || c["suggested"] == true) && array(c, "checks").is_empty() {
        return Some("Waits for a check: press Edit, and say how to tell that it is done.".into());
    }
    if !planned || c["free"] == true {
        return None;
    }
    let nth = |c: &Value| s(c, "id").trim_start_matches('c').parse::<i64>().unwrap_or(0);
    let before = all(state, "cards").filter(|o| o["from"] == c["from"] && nth(o) < nth(c) && !["Done", "Dropped"].contains(&s(o, "column")));
    before.min_by_key(|o| nth(o)).map(|o| format!("Waits for {}, which comes before it in the same plan.", s(o, "id")))
}
/// The next card to start, or none: none is ready, or one is still being worked on.
pub fn due(state: &Value) -> Option<&Value> {
    if all(state, "cards").any(|c| BUSY.contains(&s(c, "column"))) {
        return None;
    }
    let mut ready: Vec<&Value> = all(state, "cards").filter(|c| c["column"] == "Ready" && waits(state, c).is_none()).collect();
    ready.sort_by_key(|c| (-number(&c["priority"]), number(&c["since"])));
    ready.first().copied()
}
/// The card that is to put this lesson in the project, while there is one.
pub fn moving<'a>(state: &'a Value, lesson: &str) -> Option<&'a str> {
    all(state, "cards").find(|c| c["lesson"] == lesson && !["Done", "Dropped"].contains(&s(c, "column"))).map(|c| s(c, "id"))
}
/// What was being done, or waits for an answer.
pub fn under_way(state: &Value) -> Vec<Value> {
    let cards = all(state, "cards").filter(|c| BUSY.contains(&s(c, "column")) || c["column"] == "Stuck");
    cards.chain(all(state, "ideas").filter(|i| ["Planning", "Asking"].contains(&s(i, "column")))).map(|c| json!({"id": c["id"], "turn": c["turn"]})).collect()
}

/// Words with one space between them.
fn plain(v: &Value) -> String {
    text(v).split_whitespace().collect::<Vec<_>>().join(" ")
}
/// Why this cannot be a lesson, or be what the lesson `of` says from now on (docs/MEMORY.md).
pub fn no_lesson(state: &Value, of: &str, said: &Value) -> Option<String> {
    let said = plain(said);
    let long = said.chars().count();
    if said.is_empty() {
        return Some("Say what every card should be held to.".into());
    }
    if long > LESSON {
        return Some(format!("A lesson for every card has at most {LESSON} characters, and this has {long}. Say it shorter, or keep it for this card only."));
    }
    if all(state, "lessons").any(|l| l["id"] != of && l["text"] == said.as_str()) {
        return Some("Every card is held to that already.".into());
    }
    if of.is_empty() && all(state, "lessons").count() >= MAX_LESSONS {
        return Some(format!("There are {MAX_LESSONS} lessons, which is the most. Remove one first."));
    }
    None
}
/// What the check said of a lesson: it answers to each by its id.
fn held<'a>(checks: &'a [Value], id: &str) -> Option<&'a str> {
    checks.iter().filter_map(Value::as_str).find_map(|c| c.trim().strip_prefix(id)?.strip_prefix(':')).map(str::trim)
}

/// What an agent would do later, of those that have a name.
fn ideas_in(p: &Value) -> Vec<Value> {
    array(p, "suggestions").iter().filter(|x| !text(&x["title"]).trim().is_empty()).take(MAX_SUGGESTIONS).cloned().collect()
}

/// How the reason begins when a check could not run because of the checkout or the machine.
pub const UNCHECKED: &str = "the change could not be checked, because of the setup and not the change";

pub struct Board {
    pub state: Value,
    /// Builds a card may have before it asks you.
    pub tries: i64,
    /// Dollars a card may cost before it asks you.
    pub limit: f64,
    /// Dollars a card has cost so far.
    pub spent: Box<dyn Fn(&str) -> f64 + Send>,
    pub now: Box<dyn Fn() -> u64 + Send>,
}

impl Board {
    fn get(&self, id: &str) -> &Value {
        self.state["cards"].get(id).unwrap_or(&self.state["ideas"][id])
    }
    fn it(&mut self, id: &str) -> &mut Value {
        let what = if self.state["cards"].get(id).is_some() { "cards" } else { "ideas" };
        &mut self.state[what][id]
    }
    fn is_idea(&self, id: &str) -> bool {
        self.state["ideas"].get(id).is_some()
    }
    fn forget(&mut self, id: &str, keys: &[&str]) {
        if let Some(m) = self.it(id).as_object_mut() {
            for k in keys {
                m.shift_remove(*k);
            }
        }
    }
    fn next_id(&mut self, letter: char) -> String {
        let n = number(&self.state["next"]);
        self.state["next"] = json!(n + 1);
        format!("{letter}{n}")
    }
    fn over(&self, id: &str) -> bool {
        self.get(id)["limit"].as_f64().unwrap_or(self.limit) - (self.spent)(id) < LEAST
    }
    fn at_limit(&self, id: &str) -> String {
        format!("It has cost {}, and its limit is {}.", dollars((self.spent)(id)), dollars(self.get(id)["limit"].as_f64().unwrap_or(0.0)))
    }

    /// The id it got, or none for an issue that is here already.
    fn add(&mut self, c: &Value, from: &str) -> Option<String> {
        let issue = c["issue"].as_i64().filter(|n| *n > 0);
        // An issue is one card for good, also when that was dropped.
        if issue.is_some() && all(&self.state, "cards").any(|c| c["issue"].as_i64() == issue) {
            return None;
        }
        // So are the checks that failed on one commit.
        let ci = c["ci"].as_str().filter(|x| !x.is_empty());
        if ci.is_some() && all(&self.state, "cards").any(|c| c["ci"].as_str() == ci) {
            return None;
        }
        let id = self.next_id('c');
        let title = line(&text(&c["title"]), 120);
        let mut card = json!({
            "id": id, "title": if title.is_empty() { "Untitled" } else { &title }, "text": line(&text(&c["text"]), 4000), "checks": lines(&c["checks"], 12),
            "priority": number(&c["priority"]), "from": from, "column": "Backlog", "turn": 0, "tries": 0, "limit": self.limit, "since": (self.now)(), "why": "",
        });
        if let Some(n) = issue {
            card["issue"] = json!(n);
        }
        if let Some(commit) = ci {
            card["ci"] = json!(commit);
        }
        self.state["cards"][&id] = card;
        Some(id)
    }

    fn set(&mut self, id: &str, column: &str, why: &str) -> i64 {
        let now = (self.now)();
        let it = self.it(id);
        let turn = number(&it["turn"]) + 1;
        it["column"] = json!(column);
        it["why"] = json!(why);
        it["turn"] = json!(turn);
        it["since"] = json!(now);
        turn
    }
    fn send(&mut self, id: &str, column: &str, to: &str, mut payload: Value, why: &str) -> Out {
        let turn = self.set(id, column, why);
        payload["card"] = json!({"id": id, "turn": turn});
        Some(json!({"payload": payload, "to": [to], "replaces": id}))
    }
    fn ask(&mut self, id: &str, column: &str, who: &str, why: &str, notes: Vec<String>, buttons: Buttons) -> Out {
        let next = number(&self.get(id)["turn"]) + 1;
        let pairs: Vec<Value> = buttons.iter().map(|(b, l)| json!([b, l])).collect();
        self.it(id)["asking"] = json!({"column": column, "who": who, "why": why, "notes": notes, "buttons": pairs});
        let shown: Vec<&str> = std::iter::once(why).chain(notes.iter().map(String::as_str)).filter(|n| !n.is_empty()).collect();
        let options: Vec<Value> = buttons.iter().map(|(b, l)| json!({"id": b, "label": l, "text": format!("{b} ({id}#{next})")})).collect();
        let payload = json!({"title": format!("{} ({id})", s(self.get(id), "title")), "notes": shown, "options": options});
        self.send(id, column, who, payload, why)
    }
    fn asked(&self, id: &str) -> (Value, Vec<String>, Buttons) {
        let a = self.get(id)["asking"].clone();
        let notes = array(&a, "notes").iter().map(text).collect();
        let buttons = array(&a, "buttons").iter().map(|p| (text(&p[0]), text(&p[1]))).collect();
        (a, notes, buttons)
    }
    fn ask_again(&mut self, id: &str) -> Out {
        let (a, notes, buttons) = self.asked(id);
        self.ask(id, s(&a, "column"), s(&a, "who"), s(&a, "why"), notes, buttons)
    }
    fn rest(&mut self, id: &str, column: &str, why: &str) -> Out {
        self.set(id, column, why);
        self.forget(id, &["wish"]);
        // A card whose plan came to nothing is a card again.
        if column == "Dropped"
            && self.is_idea(id)
            && let Some(card) = self.get(id)["card"].as_str().map(String::from)
        {
            self.set(&card, "Backlog", "Its plan was dropped.");
        }
        None
    }
    fn wish(&self, id: &str) -> Option<String> {
        self.get(id)["wish"].as_str().map(String::from)
    }

    /// The build stopped at the tests because it could not lock them. They may be there all the same.
    fn unlocked(task: &Value) -> bool {
        is(&task["stopped"]) && is(&task["worktree"]) && !is(&task["tests"]) && s(task, "why").starts_with("the tests could not be locked")
    }
    /// The code is there and committed, but its check could not run here: nothing says that the code is wrong.
    pub fn unchecked(task: &Value) -> bool {
        is(&task["stopped"]) && is(&task["commit"]) && s(task, "why").starts_with(UNCHECKED)
    }
    /// The task goes on from where it was stopped.
    fn resume(&mut self, id: &str) {
        if let Some(t) = self.it(id)["task"].as_object_mut() {
            t.shift_remove("stopped");
            t.shift_remove("why");
        }
    }
    fn stuck(&mut self, id: &str, why: &str, notes: Vec<String>) -> Out {
        let c = self.get(id);
        let task = &c["task"];
        let mut buttons = Vec::new();
        if c["clash"] == true {
            buttons.push(b("land", "Try the merge again"));
        }
        if self.over(id) {
            buttons.push(b("more", &format!("Let it cost {} more", dollars(self.limit))));
        } else {
            if is(task) && !is(&task["stopped"]) {
                buttons.push(b("on", if c["at"] == "review" { "Review it again" } else { "Go on with it" }));
            }
            if Self::unchecked(task) {
                buttons.push(b("check", "Check it again"));
                buttons.push(b("pass", "I checked it myself: go on to the review"));
            }
            if Self::unlocked(task) {
                buttons.push(b("keep", "Keep its tests and write the code"));
            }
            buttons.push(b("again", "Start it again from nothing"));
        }
        buttons.push(b("drop", "Drop the card"));
        self.ask(id, "Stuck", "help", why, notes, buttons)
    }

    fn build(&mut self, id: &str) -> Out {
        self.it(id)["at"] = json!("build");
        if self.over(id) {
            return self.stuck(id, &self.at_limit(id), vec![]);
        }
        let c = self.get(id).clone();
        let tries = number(&c["tries"]);
        if tries >= self.tries {
            return self.stuck(id, &format!("It was built {tries} times and is still not right."), array(&c["task"], "findings").iter().map(text).collect());
        }
        self.it(id)["tries"] = json!(tries + 1);
        let (title, body) = (s(&c, "title"), s(&c, "text"));
        let mut task = if is(&c["task"]) {
            c["task"].clone()
        } else {
            json!({"id": id, "risk": "normal", "route": [], "log": [], "sessions": {}, "totals": {}, "ask": format!("{title}\n\n{body}"), "spec": {"text": if body.is_empty() { title } else { body }, "checks": c["checks"]}})
        };
        // `findings` is only why it came back this time. What the person said is kept on the card, for whoever builds it next.
        if !array(&c, "sentBack").is_empty() {
            task["sentBack"] = c["sentBack"].clone();
        }
        // As they are now: one that was removed since the last build does not hold any more.
        let lessons = self.lessons();
        if lessons.is_empty() {
            if let Some(t) = task.as_object_mut() {
                t.shift_remove("lessons");
            }
        } else {
            task["lessons"] = json!(lessons);
        }
        self.send(id, "Building", "bench", task, s(&c, "why"))
    }
    fn fresh(&mut self, id: &str) -> Out {
        let why = if is(&self.get(id)["task"]) { "Started again from nothing." } else { "" };
        self.forget(id, &["task", "review"]);
        let c = self.it(id);
        c["why"] = json!(why);
        c["tries"] = json!(0);
        self.build(id)
    }
    fn review(&mut self, id: &str) -> Out {
        self.it(id)["at"] = json!("review");
        if self.over(id) {
            return self.stuck(id, &self.at_limit(id), vec![]);
        }
        let t = &self.get(id)["task"];
        let payload = json!({"branch": t["branch"], "commit": t["commit"]});
        self.send(id, "Review", "review", payload, "")
    }
    fn redo(&mut self, id: &str, findings: Vec<String>, why: &str) -> Out {
        let c = self.it(id);
        c["task"]["findings"] = json!(findings);
        c["why"] = json!(why);
        self.build(id)
    }

    fn built(&mut self, id: &str, p: &Value) -> Out {
        let mut task = p.clone();
        if let Some(m) = task.as_object_mut() {
            m.shift_remove("card");
        }
        self.it(id)["task"] = task.clone();
        if let Some(to) = self.wish(id) {
            return self.rest(id, &to, "");
        }
        if is(&task["stopped"]) {
            let why = if task["why"].is_null() { "The build stopped.".into() } else { line(&text(&task["why"]), 1000) };
            let notes = if Self::unchecked(&task) { lines(&task["verified"]["checks"], 12) } else { vec![] };
            return self.stuck(id, &why, notes);
        }
        if task["verified"]["passed"] != true {
            let mut why = lines(&task["verified"]["checks"], 12 + MAX_LESSONS);
            if why.is_empty() {
                why.push("The check did not pass.".into());
            }
            return self.redo(id, why, "The check did not pass, so it was sent back.");
        }
        self.review(id)
    }
    fn reviewed(&mut self, id: &str, r: &Value) -> Out {
        self.it(id)["review"] = r.clone();
        let (touched, unchecked, skipped) = (array(r, "touched"), array(r, "unchecked"), array(r, "skipped"));
        if !touched.is_empty() && !unchecked.is_empty() && touched.iter().all(|d| unchecked.contains(d) || skipped.contains(d)) {
            return self.stuck(id, "No reviewer gave an answer, so it was not reviewed.", vec![]);
        }
        let open: Vec<&Value> = array(r, "findings").iter().filter(|f| f["stands"] != false).collect();
        let serious: Vec<String> = open.iter().filter(|f| is(&f["serious"])).map(|f| says(f)).collect();
        if !serious.is_empty() {
            let why = format!("The reviewer sent it back: {}", serious[0]);
            return self.redo(id, serious, &why);
        }
        let mut notes: Vec<String> = array(self.get(id), "sentBack").iter().map(|x| format!("You sent it back before: {}", text(x))).collect();
        let deleted = texts(&self.get(id)["task"], "deleted");
        if !deleted.is_empty() {
            let more = deleted.len().saturating_sub(20);
            notes.push(format!("It deletes {}{}", deleted.iter().take(20).cloned().collect::<Vec<_>>().join(", "), if more > 0 { format!(" and {more} more") } else { String::new() }));
        }
        if self.get(id)["task"]["verified"]["person"] == true {
            notes.push("Its check could not run here, and you said that you checked it yourself.".into());
        }
        let task = &self.get(id)["task"];
        let (checks, lessons) = (array(&task["verified"], "checks"), array(task, "lessons"));
        let of_lesson = |x: &&Value| lessons.iter().any(|l| held(std::slice::from_ref(*x), s(l, "id")).is_some());
        notes.extend(checks.iter().filter(|x| !of_lesson(x)).map(|x| format!("Checked: {}", text(x))));
        notes.extend(lessons.iter().map(|l| match held(checks, s(l, "id")) {
            Some(what) => format!("Your lesson \"{}\": {what}", s(l, "text")),
            None => format!("NOT CHECKED, your lesson: {}", s(l, "text")),
        }));
        notes.extend(open.iter().map(|f| format!("Noted by a reviewer: {}", says(f))));
        if !unchecked.is_empty() {
            notes.push(format!("NOT CHECKED, the reviewer failed: {}", unchecked.iter().map(text).collect::<Vec<_>>().join(", ")));
        }
        if !array(r, "rest").is_empty() {
            notes.push(format!("No reviewer looked at: {}", array(r, "rest").iter().map(|x| s(x, "path")).collect::<Vec<_>>().join(", ")));
        }
        notes.push(format!("It cost {}.", dollars((self.spent)(id))));
        let ideas = ideas_in(&self.get(id)["task"]["built"]);
        self.suggest(id, &ideas);
        self.ask(id, "Approve", "approve", "May this be merged into the project branch?", notes, vec![b("land", "Merge it"), b("drop", "Drop the card")])
    }
    fn landed(&mut self, id: &str, p: &Value) -> Out {
        if is(&p["clash"]) {
            // You said yes to this commit, so the merge may be tried again without paying for another review.
            self.it(id)["clash"] = json!(true);
            // Test programs draw lines, which say nothing here.
            let why = text(&p["clash"]).replace('⎯', " ").split_whitespace().collect::<Vec<_>>().join(" ");
            return self.stuck(id, &why, vec![]);
        }
        self.it(id)["commit"] = p["commit"].clone();
        // It put a lesson in the project, where every agent reads it.
        if let Some(l) = self.get(id)["lesson"].as_str().map(String::from) {
            self.unlearn(&l);
        }
        // What a reviewer noted and nobody had to mend comes back as a card of its own.
        for f in array(&self.get(id)["review"].clone(), "findings").iter().filter(|f| f["stands"] != false && !is(&f["serious"])) {
            let card = json!({"title": format!("Look at {}: {}", s(f, "path"), line(s(f, "problem"), 80)), "text": format!("{}\n\nThe line: {}", says(f), s(f, "text"))});
            self.add(&card, id);
        }
        self.rest(id, "Done", "")
    }

    fn plan(&mut self, id: &str) -> Out {
        let i = self.get(id);
        let mut payload = json!({"idea": if is(&i["text"]) { &i["text"] } else { &i["title"] }, "answers": i["answers"]});
        let lessons = self.lessons();
        if !lessons.is_empty() {
            payload["lessons"] = json!(lessons);
        }
        self.send(id, "Planning", "plan", payload, "")
    }
    /// A card that is too big for one build goes to the planner, as an idea does. It stays, and knows which cards it became.
    fn split(&mut self, id: &str) -> Out {
        let c = self.get(id).clone();
        let body = s(&c, "text");
        let mut whole = format!("{}\n\n{body}", s(&c, "title"));
        for check in array(&c, "checks").iter().map(text).filter(|x| !body.contains(x.as_str())) {
            whole += &format!("\n- [ ] {check}");
        }
        let idea = self.next_id('i');
        self.state["ideas"][&idea] = json!({"id": idea, "title": c["title"], "text": whole, "answers": [], "column": "Planning", "turn": 0, "card": id});
        self.set(id, "Planned", &format!("Being planned, as {idea}."));
        self.plan(&idea)
    }
    fn planned(&mut self, id: &str, p: &Value) -> Out {
        let drop = b("drop", "Drop the idea");
        if is(&p["question"]) && array(self.get(id), "answers").len() < MAX_QUESTIONS {
            let question = line(&text(&p["question"]), 400);
            let options = lines(&p["options"], 4);
            let i = self.it(id);
            i["question"] = json!(question);
            i["options"] = json!(options);
            let buttons = options.iter().enumerate().map(|(n, o)| (format!("option{n}"), o.clone())).chain([drop]).collect();
            return self.ask(id, "Asking", "help", &question, vec![], buttons);
        }
        let made: Vec<Value> = array(p, "cards").iter().take(MAX_CARDS).cloned().collect();
        let ideas = ideas_in(p);
        if made.is_empty() && ideas.is_empty() {
            return self.ask(id, "Asking", "help", "The planner made no cards.", vec![], vec![b("again", "Ask it again"), drop]);
        }
        let whole = self.get(id)["card"].as_str().map(String::from);
        let issue = whole.as_ref().map(|c| self.get(c)["issue"].clone()).filter(is);
        let mut into = Vec::new();
        for (n, c) in made.iter().enumerate() {
            // Only these three: what else an agent writes here is not its to say.
            let c = json!({"title": c["title"], "text": c["text"], "checks": c["checks"], "priority": made.len() - n});
            if let Some(new) = self.add(&c, id) {
                if let Some(n) = &issue {
                    self.it(&new)["of"] = n.clone();
                }
                into.push(new);
            }
        }
        self.suggest(id, &ideas);
        let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
        let mut why = count(made.len(), "card");
        if !ideas.is_empty() {
            why += &format!(", {}", count(ideas.len(), "suggestion"));
        }
        if let Some(whole) = whole {
            self.set(&whole, "Planned", &if into.is_empty() { format!("It became {why}.") } else { format!("Split into {}.", into.join(", ")) });
            self.it(&whole)["into"] = json!(into);
        }
        self.rest(id, "Planned", &why)
    }
    /// Puts ideas for later before a person. One that a card had before, such as in its last try, is not asked about again.
    fn suggest(&mut self, from: &str, ideas: &[Value]) {
        for i in ideas {
            let title = line(&text(&i["title"]), 120);
            let known = self.state["suggestions"].as_object().is_some_and(|m| m.values().any(|x| x["from"] == from && x["title"] == title.as_str()));
            if !known {
                let new = self.next_id('s');
                self.state["suggestions"][&new] = json!({"id": new, "title": title, "text": line(&text(&i["text"]), 4000), "from": from, "column": "Suggested"});
            }
        }
    }
    /// What a person does with something an agent suggested. Posting it is done elsewhere, and only noted here.
    fn suggested(&mut self, p: &Value) -> Out {
        let id = s(p, "suggestion");
        let it = self.state["suggestions"].get(id).filter(|i| i["column"] == "Suggested")?.clone();
        let to = match s(p, "do") {
            "card" => {
                let or = |k: &str| if is(&p[k]) { p[k].clone() } else { it[k].clone() };
                let new = self.add(&json!({"title": or("title"), "text": or("text"), "checks": p["checks"]}), s(&it, "from"))?;
                self.it(&new)["suggested"] = json!(true);
                "Card"
            }
            "drop" => "Dropped",
            "posted" => "Posted",
            _ => return None,
        };
        let it = &mut self.state["suggestions"][id];
        it["column"] = json!(to);
        it["url"] = p["url"].clone();
        None
    }

    /// What every card is held to, as an agent is told it.
    fn lessons(&self) -> Vec<Value> {
        all(&self.state, "lessons").map(|l| json!({"id": l["id"], "text": l["text"]})).collect()
    }
    fn learn(&mut self, said: &Value, from: &str) {
        if no_lesson(&self.state, "", said).is_none() {
            let id = self.next_id('l');
            self.state["lessons"][&id] = json!({"id": id, "text": plain(said), "from": from});
        }
    }
    fn unlearn(&mut self, id: &str) {
        if let Some(m) = self.state["lessons"].as_object_mut() {
            m.shift_remove(id);
        }
    }
    /// What a person does with the lessons. Nothing an agent says comes here.
    fn lesson(&mut self, p: &Value) {
        let id = s(p, "id");
        if s(p, "do") == "add" {
            return self.learn(&p["text"], "you");
        }
        let Some(l) = self.state["lessons"].get(id).cloned() else { return };
        match s(p, "do") {
            "edit" if no_lesson(&self.state, id, &p["text"]).is_none() => self.state["lessons"][id]["text"] = json!(plain(&p["text"])),
            "remove" => self.unlearn(id),
            // A card like any other: built, checked, and merged only on a yes. Until then the lesson stays.
            "project" if moving(&self.state, id).is_none() => {
                let said = s(&l, "text");
                let card = json!({
                    "title": format!("Put a lesson in AGENTS.md: {said}"),
                    "text": format!("Add this to AGENTS.md at the root of the project, where it fits best, and make the file if there is none. Change nothing else:\n\n{said}"),
                    "checks": [format!("AGENTS.md says: {said}"), "No other file changed"],
                });
                if let Some(new) = self.add(&card, "you") {
                    self.it(&new)["lesson"] = json!(id);
                }
            }
            _ => {}
        }
    }

    fn land(&mut self, id: &str) -> Out {
        let c = self.get(id);
        let payload = json!({"task": c["task"], "title": c["title"]});
        self.send(id, "Landing", "land", payload, "")
    }
    /// One of your buttons.
    fn said(&mut self, id: &str, what: &str) -> Out {
        if what == "drop" {
            return self.rest(id, "Dropped", "");
        }
        if self.is_idea(id) {
            let i = self.it(id);
            if let Some(answer) = what.strip_prefix("option").and_then(|n| n.parse::<usize>().ok()).and_then(|n| i["options"].get(n).cloned()) {
                let said = json!({"question": i["question"], "answer": answer});
                if let Some(a) = i["answers"].as_array_mut() {
                    a.push(said)
                }
            }
            return self.plan(id);
        }
        self.forget(id, &["clash"]);
        if what == "land" {
            return self.land(id);
        }
        let more = self.limit;
        let c = self.it(id);
        if what == "more" {
            c["limit"] = json!(c["limit"].as_f64().unwrap_or(0.0) + more);
        }
        c["tries"] = json!(0);
        if what == "again" {
            return self.fresh(id);
        }
        if what == "keep" && Self::unlocked(&self.get(id)["task"]) {
            let c = self.it(id);
            if let Some(t) = c["task"].as_object_mut() {
                t.shift_remove("stopped");
                t.shift_remove("why");
                t.insert("keep".into(), json!(true));
            }
            c["why"] = json!("");
            return self.build(id);
        }
        if ["check", "pass"].contains(&what) && Self::unchecked(&self.get(id)["task"]) {
            self.resume(id);
            let c = self.it(id);
            c["why"] = json!("");
            if what == "pass" {
                c["task"]["verified"]["person"] = json!(true);
                return self.review(id);
            }
            c["task"]["recheck"] = json!(true);
            return self.build(id);
        }
        if self.get(id)["at"] == "review" {
            return self.review(id);
        }
        if is(&self.get(id)["task"]["stopped"]) { self.fresh(id) } else { self.build(id) }
    }

    fn lost(&mut self, id: &str, p: &Value) -> Out {
        let code = s(p, "code");
        let message = line(&text(&p["message"]), 400);
        let why = if code == "closed" {
            "The workshop was closed while this was under way.".to_string()
        } else {
            format!("The step \"{}\" did not finish: {}", s(p, "neuron"), if message.is_empty() { code } else { &message })
        };
        let column = s(self.get(id), "column").to_string();
        let idea = self.is_idea(id);
        let unanswered = "You closed the question without an answer.";
        if ["Approve", "Stuck", "Asking"].contains(&column.as_str()) {
            if code != "quiet" {
                if column != "Stuck" {
                    return self.ask_again(id);
                }
                let (a, notes, _) = self.asked(id);
                return self.stuck(id, s(&a, "why"), notes);
            }
            return if column == "Approve" { self.stuck(id, unanswered, vec![]) } else { self.rest(id, if idea { "Dropped" } else { "Backlog" }, unanswered) };
        }
        if idea {
            return self.ask(id, "Asking", "help", &why, vec![], vec![b("again", "Ask the planner again"), b("drop", "Drop the idea")]);
        }
        if let Some(to) = self.wish(id) {
            return self.rest(id, &to, "");
        }
        // Merging looks first whether it is merged already, so it can be asked again.
        if column == "Landing" && !is(&self.get(id)["relanded"]) {
            self.it(id)["relanded"] = json!(true);
            return self.land(id);
        }
        self.stuck(id, &why, vec![])
    }

    fn moved(&mut self, id: &str, p: &Value) -> Out {
        let column = s(self.get(id), "column").to_string();
        let at = |columns: &[&str]| columns.contains(&column.as_str());
        match s(p, "do") {
            "priority" if at(&["Backlog", "Ready"]) => self.it(id)["priority"] = json!(number(&p["priority"])),
            "plan" if at(&["Backlog"]) => return self.split(id),
            // Now, and not after the cards before it in its plan.
            "anyway" if at(&["Backlog", "Ready"]) => {
                self.it(id)["free"] = json!(true);
                return self.rest(id, "Ready", "");
            }
            "ready" if at(&["Backlog", "Dropped"]) => return self.rest(id, "Ready", ""),
            what @ ("back" | "drop") => {
                let to = if what == "drop" { "Dropped" } else { "Backlog" };
                if at(&["Building"]) {
                    self.it(id)["wish"] = json!(to);
                } else if at(&["Review", "Approve", "Stuck"]) {
                    // Whatever is open under the card's key ends.
                    return self.send(id, to, "stop", json!({}), "");
                } else if at(&["Backlog", "Ready"]) {
                    return self.rest(id, to, "");
                }
            }
            "redo" => {
                let note = text(&p["note"]);
                let task = &self.get(id)["task"];
                if !note.trim().is_empty() && is(task) && (!is(&task["stopped"]) || Self::unchecked(task)) && at(&["Approve", "Stuck"]) {
                    self.resume(id);
                    if p["keep"] == true {
                        self.learn(&p["note"], id);
                    }
                    let mut said = array(self.get(id), "sentBack").to_vec();
                    said.push(json!(line(&note, 2000)));
                    let c = self.it(id);
                    c["sentBack"] = json!(said);
                    c["tries"] = json!(0);
                    return self.redo(id, vec![format!("The person who approves says: {}", line(&note, 2000))], &format!("You sent it back: {}", line(&note, 200)));
                }
            }
            _ => {}
        }
        None
    }
    fn edited(&mut self, e: &Value) -> Out {
        let id = s(e, "id");
        let c = self.state["cards"].get_mut(id)?;
        if ["Backlog", "Ready"].contains(&s(c, "column")) {
            let title = line(&text(&e["title"]), 120);
            if !title.is_empty() {
                c["title"] = json!(title);
            }
            c["text"] = json!(line(&text(&e["text"]), 4000));
            c["checks"] = json!(lines(&e["checks"], 12));
        }
        None
    }

    pub fn decide(&mut self, p: &Value) -> Out {
        if is(&p["idea"]) && !is(&p["card"]) {
            let id = self.next_id('i');
            self.state["ideas"][&id] = json!({"id": id, "title": line(&text(&p["idea"]), 4000), "answers": [], "column": "Planning", "turn": 0});
            return self.plan(&id);
        }
        if is(&p["add"]) {
            let by = if is(&p["add"]["ci"]) { "the checks on GitHub" } else { "you" };
            let from = p["add"]["issue"].as_i64().filter(|n| *n > 0).map_or(by.into(), |n| format!("#{n}"));
            self.add(&p["add"], &from);
            return None;
        }
        if is(&p["suggestion"]) {
            return self.suggested(p);
        }
        // Never from a card: that is what a build or a review sends back.
        if is(&p["lesson"]) && p["card"].is_null() {
            self.lesson(&p["lesson"]);
            return None;
        }
        if is(&p["edit"]) {
            return self.edited(&p["edit"]);
        }
        if let Some(id) = p["move"].as_str() {
            return if self.state["cards"].get(id).is_some() { self.moved(id, p) } else { None };
        }
        if is(&p["next"]) {
            let id = s(due(&self.state)?, "id").to_string();
            return self.fresh(&id);
        }
        let button = p.as_str().and_then(|t| BUTTON.captures(t));
        let (id, turn) = match &button {
            Some(m) => (m[2].to_string(), m[3].parse().ok()?),
            None => {
                let about = if is(&p["lost"]) { &p["lost"] } else { &p["card"] };
                (about["id"].as_str()?.to_string(), about["turn"].as_i64()?)
            }
        };
        if self.get(&id).is_null() || number(&self.get(&id)["turn"]) != turn {
            return None; // late: it has moved on
        }
        if let Some(m) = button {
            return self.said(&id, &m[1]);
        }
        if is(&p["lost"]) {
            return self.lost(&id, p);
        }
        match s(self.get(&id), "column") {
            "Planning" => self.planned(&id, p),
            "Building" => self.built(&id, p),
            "Review" => self.reviewed(&id, &p["review"]),
            "Landing" => self.landed(&id, p),
            _ => None,
        }
    }
}
