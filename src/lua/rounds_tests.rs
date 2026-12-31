//! Unit tests for the shipped Lua round modules in `games/`.
//! They run the real scripts through `RoundEngine` — no server or DB needed.

use super::{LuaCommand, RoundEngine};
use serde_json::{Value, json};
use std::path::PathBuf;

fn games_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("games")
}

fn roster(ids: &[&str]) -> Vec<Value> {
    roster_with_scores(&ids.iter().map(|id| (*id, 0)).collect::<Vec<_>>())
}

fn roster_with_scores(players: &[(&str, i32)]) -> Vec<Value> {
    players
        .iter()
        .enumerate()
        .map(|(i, (id, score))| {
            json!({"id": id, "name": format!("Игрок{}", i + 1), "emoji": "🙂", "score": score})
        })
        .collect()
}

fn load(module: &str, ids: &[&str], config: Value) -> RoundEngine {
    RoundEngine::load(&games_dir().join(module), &roster(ids), &config).unwrap()
}

fn load_with_scores(module: &str, players: &[(&str, i32)], config: Value) -> RoundEngine {
    RoundEngine::load(
        &games_dir().join(module),
        &roster_with_scores(players),
        &config,
    )
    .unwrap()
}

fn score_cmds(cmds: &[LuaCommand]) -> Vec<(String, i32)> {
    cmds.iter()
        .filter_map(|c| match c {
            LuaCommand::AddScore { player_id, points } => Some((player_id.clone(), *points)),
            _ => None,
        })
        .collect()
}

fn has_finish(cmds: &[LuaCommand]) -> bool {
    cmds.iter().any(|c| matches!(c, LuaCommand::FinishRound))
}

fn sounds(cmds: &[LuaCommand]) -> Vec<String> {
    cmds.iter()
        .filter_map(|c| match c {
            LuaCommand::PlaySound { name } => Some(name.clone()),
            _ => None,
        })
        .collect()
}

fn screen_views(cmds: &[LuaCommand]) -> Vec<Value> {
    cmds.iter()
        .filter_map(|c| match c {
            LuaCommand::RenderScreen(v) => Some(v.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn bluff_club_hides_truth_label_until_results() {
    let e = load("bluff_club", &["p1", "p2"], json!({"answer":"секрет"}));
    e.on_start().unwrap();
    e.on_player_action("p1", json!({"text":"ложный ответ"}))
        .unwrap();
    e.on_host_action("reveal", json!({})).unwrap();
    let cmds = e.drain_commands();
    let screen_text = screen_views(&cmds)
        .iter()
        .map(|view| view["text"].as_str().unwrap_or_default())
        .collect::<String>();
    assert!(!screen_text.contains("truth"));
    assert!(!screen_text.contains("truth"));
    assert!(!screen_text.contains("Правильный вариант"));
    let p2_views = player_views(&cmds, "p2");
    let choices = p2_views[0]["buttons"].as_array().unwrap();
    assert!(choices.iter().any(|button| button["label"] == "секрет"));
    e.on_player_action("p2", json!({"choice":"truth"})).unwrap();
    e.on_host_action("tally", json!({})).unwrap();
    let text = screen_views(&e.drain_commands())
        .iter()
        .map(|view| view["text"].as_str().unwrap_or_default())
        .collect::<String>();
    assert!(text.contains("секрет"));
}

#[test]
fn challenge_advances_through_image_pool_in_order() {
    let e = load(
        "new_year_challenge",
        &["p1"],
        json!({"images": ["https://example.test/one.png", "https://example.test/two.png"]}),
    );
    e.on_start().unwrap();
    assert_eq!(
        screen_views(&e.drain_commands())[0]["image_url"],
        "https://example.test/one.png"
    );
    e.on_host_action("vote", json!({})).unwrap();
    e.drain_commands();
    e.on_player_action("p1", json!({"choice":"p1"})).unwrap();
    e.drain_commands();
    e.on_host_action("end_vote", json!({})).unwrap();
    e.drain_commands();
    e.on_host_action("skip:p1", json!({})).unwrap();
    e.drain_commands();
    e.on_host_action("complete", json!({})).unwrap();
    e.drain_commands();
    e.on_host_action("finish", json!({})).unwrap();
    let cmds = e.drain_commands();
    assert_eq!(
        screen_views(&cmds)[0]["image_url"],
        "https://example.test/two.png"
    );
    assert!(!has_finish(&cmds));
}

fn player_views(cmds: &[LuaCommand], pid: &str) -> Vec<Value> {
    cmds.iter()
        .filter_map(|c| match c {
            LuaCommand::RenderPlayer { player_id, view } if player_id == pid => Some(view.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn funniest_answer_full_flow() {
    let e = load(
        "funniest_answer",
        &["p1", "p2", "p3"],
        json!({"question": "Тестовый вопрос?", "scoring": {"per_vote": 100}}),
    );
    e.on_start().unwrap();
    let cmds = e.drain_commands();
    assert!(matches!(&cmds[0], LuaCommand::RenderScreen(v) if v["text"] == "Тестовый вопрос?"));

    // Input phase: everyone answers.
    for (pid, text) in [("p1", "шутка1"), ("p2", "шутка2"), ("p3", "шутка3")] {
        e.on_player_action(pid, json!({"text": text})).unwrap();
        let commands = e.drain_commands();
        if pid == "p3" {
            assert!(
                host_views(&commands)
                    .iter()
                    .any(|view| view["title"] == "Все ответы получены")
            );
        }
    }

    // A single host action displays all answers without author names.
    e.on_host_action("show", json!({})).unwrap();
    let cmds = e.drain_commands();
    let display = &screen_views(&cmds)[0];
    assert_eq!(display["text"], "1. шутка1\n\n2. шутка2\n\n3. шутка3");
    assert_eq!(host_views(&cmds)[0]["buttons"][0]["id"], "vote");

    // Voting: own answer must be excluded from each player's options.
    e.on_host_action("vote", json!({})).unwrap();
    let cmds = e.drain_commands();
    let p1_options = player_views(&cmds, "p1").last().unwrap()["buttons"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(p1_options.len(), 2);
    assert!(p1_options.iter().all(|b| b["id"] != "p1"));
    assert_eq!(p1_options[0]["label"], "2. шутка2");
    assert_eq!(screen_views(&cmds)[0]["text"], display["text"]);

    // Self-vote is rejected; votes for others count.
    e.on_player_action("p1", json!({"choice": "p1"})).unwrap();
    assert!(player_views(&e.drain_commands(), "p1").is_empty());
    e.on_player_action("p1", json!({"choice": "p2"})).unwrap();
    e.drain_commands();
    e.on_player_action("p3", json!({"choice": "p2"})).unwrap();
    e.drain_commands();
    e.on_player_action("p2", json!({"choice": "p1"})).unwrap();
    e.drain_commands();

    // End vote: p2 gets 2 votes, p1 gets 1.
    e.on_host_action("end_vote", json!({})).unwrap();
    let cmds = e.drain_commands();
    assert_eq!(
        screen_views(&cmds)[0]["text"],
        "1. шутка1 — 1 гол.\n\n2. шутка2 — 2 гол.\n\n3. шутка3 — 0 гол."
    );
    let mut scores = score_cmds(&cmds);
    scores.sort();
    assert_eq!(scores, vec![("p1".into(), 100), ("p2".into(), 200)]);

    e.on_host_action("finish", json!({})).unwrap();
    assert!(has_finish(&e.drain_commands()));
}

#[test]
fn funniest_answer_waits_for_host_without_timers() {
    let e = load("funniest_answer", &["p1", "p2"], json!({}));
    e.on_start().unwrap();
    e.drain_commands();
    e.on_player_action("p1", json!({"text": "a"})).unwrap();
    e.on_player_action("p2", json!({"text": "b"})).unwrap();
    e.drain_commands();
    e.on_host_action("show", json!({})).unwrap();
    e.on_host_action("vote", json!({})).unwrap();
    e.drain_commands();
    e.on_player_action("p1", json!({"choice": "p2"})).unwrap();
    // Nothing happens until the host ends the vote — no server timers.
    assert!(score_cmds(&e.drain_commands()).is_empty());
    e.on_host_action("end_vote", json!({})).unwrap();
    assert_eq!(score_cmds(&e.drain_commands()), vec![("p2".into(), 100)]);
}

#[test]
fn funniest_answer_no_answers_finishes() {
    let e = load("funniest_answer", &["p1"], json!({}));
    e.on_start().unwrap();
    e.drain_commands();
    e.on_host_action("show", json!({})).unwrap();
    assert!(has_finish(&e.drain_commands()));
}

#[test]
fn funniest_answer_one_submission_still_allows_non_authors_to_vote() {
    let e = load("funniest_answer", &["p1", "p2"], json!({}));
    e.on_start().unwrap();
    e.on_player_action("p1", json!({"text": "Единственный ответ"}))
        .unwrap();
    e.drain_commands();
    e.on_host_action("show", json!({})).unwrap();
    e.drain_commands();
    e.on_player_action("p2", json!({"text": "Не успел"}))
        .unwrap();
    assert!(e.drain_commands().is_empty());
    e.on_host_action("vote", json!({})).unwrap();
    let cmds = e.drain_commands();
    assert_eq!(player_views(&cmds, "p1")[0]["type"], "text_display");
    assert_eq!(player_views(&cmds, "p2")[0]["buttons"][0]["id"], "p1");
    e.on_player_action("p2", json!({"choice": "p1"})).unwrap();
    e.on_host_action("end_vote", json!({})).unwrap();
    assert_eq!(score_cmds(&e.drain_commands()), vec![("p1".into(), 100)]);
}

fn guess_config() -> Value {
    json!({"questions": [
        {"text": "Вопрос А?", "options": ["а1", "а2", "а3"]},
        {"text": "Вопрос Б?", "options": ["б1", "б2", "б3"]},
        {"text": "Вопрос В?", "options": ["в1", "в2", "в3"]}
    ]})
}

/// The 4-option button grid sent to everyone but the answer's owner.
fn guess_buttons(cmds: &[LuaCommand], pid: &str) -> Vec<Value> {
    player_views(cmds, pid).last().unwrap()["buttons"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn guess_the_answer_unique_questions_and_auto_awards() {
    let e = load("guess_the_answer", &["p1", "p2", "p3"], guess_config());
    e.on_start().unwrap();
    let cmds = e.drain_commands();

    // Each player gets a unique question (pool has 3, players 3).
    let prompts: Vec<String> = ["p1", "p2", "p3"]
        .iter()
        .map(|pid| {
            player_views(&cmds, pid).last().unwrap()["prompt"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    let mut uniq = prompts.clone();
    uniq.sort();
    uniq.dedup();
    assert_eq!(uniq.len(), 3, "questions must be unique per player");

    // Everyone answers.
    for pid in ["p1", "p2", "p3"] {
        e.on_player_action(pid, json!({"text": format!("ответ-{pid}")}))
            .unwrap();
        e.drain_commands();
    }

    // Host starts the show: first card shows player 1's question.
    e.on_host_action("show", json!({})).unwrap();
    let cmds = e.drain_commands();
    let card = screen_views(&cmds).last().unwrap().clone();
    assert_eq!(card["title"], "Игрок1");
    assert_eq!(card["text"], prompts[0]);

    // Non-owners get 4 options: 3 host-authored + the real answer, shuffled.
    let buttons = guess_buttons(&cmds, "p2");
    assert_eq!(buttons.len(), 4);
    let labels: Vec<&str> = buttons
        .iter()
        .map(|b| b["label"].as_str().unwrap())
        .collect();
    assert!(labels.contains(&"ответ-p1"));
    // Decoys are the 3 host options of the question actually assigned to p1.
    let decoys: Vec<&str> = match prompts[0].as_str() {
        "Вопрос А?" => vec!["а1", "а2", "а3"],
        "Вопрос Б?" => vec!["б1", "б2", "б3"],
        _ => vec!["в1", "в2", "в3"],
    };
    for d in &decoys {
        assert!(labels.contains(d));
    }
    // The owner does not vote — they get an instruction card instead.
    let owner_view = player_views(&cmds, "p1").last().unwrap().clone();
    assert_eq!(owner_view["type"], "text_display");

    // p2 picks the real answer, p3 picks a decoy; owner's vote is ignored.
    let correct_id = buttons.iter().find(|b| b["label"] == "ответ-p1").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let wrong_id = buttons.iter().find(|b| b["label"] == decoys[0]).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    e.on_player_action("p2", json!({"choice": correct_id}))
        .unwrap();
    e.drain_commands();
    e.on_player_action("p3", json!({"choice": wrong_id}))
        .unwrap();
    e.drain_commands();
    e.on_player_action("p1", json!({"choice": correct_id}))
        .unwrap();
    assert!(player_views(&e.drain_commands(), "p1").is_empty());

    // Reveal: the correct guesser scores automatically, the other doesn't.
    e.on_host_action("reveal", json!({})).unwrap();
    let cmds = e.drain_commands();
    assert_eq!(score_cmds(&cmds), vec![("p2".into(), 100)]);
    let revealed = screen_views(&cmds).last().unwrap().clone();
    assert!(revealed["text"].as_str().unwrap().contains("ответ-p1"));

    // Manual award still works (p3 argued their case); duplicates ignored.
    e.on_host_action("award:p3", json!({})).unwrap();
    assert_eq!(score_cmds(&e.drain_commands()), vec![("p3".into(), 100)]);
    e.on_host_action("award:p2", json!({})).unwrap();
    assert!(score_cmds(&e.drain_commands()).is_empty());

    // Advance through remaining cards without voting, then finish.
    for i in 0..3 {
        if i > 0 {
            e.on_host_action("reveal", json!({})).unwrap();
        }
        e.on_host_action("next", json!({})).unwrap();
        e.drain_commands();
    }
    e.on_host_action("finish", json!({})).unwrap();
    assert!(has_finish(&e.drain_commands()));
}

#[test]
fn guess_the_answer_removes_matching_host_option() {
    let e = load(
        "guess_the_answer",
        &["p1", "p2"],
        json!({"questions": [
            {"text": "Вопрос А?", "options": ["да", "нет", "может быть"]},
            {"text": "Вопрос Б?", "options": ["1", "2", "3"]}
        ]}),
    );
    e.on_start().unwrap();
    let start_cmds = e.drain_commands();
    let mut matching_owner = None;
    for pid in ["p1", "p2"] {
        let views = player_views(&start_cmds, pid);
        let prompt = views.last().unwrap()["prompt"]
            .as_str()
            .unwrap();
        let answer = if prompt == "Вопрос А?" {
            matching_owner = Some(pid);
            "да"
        } else {
            "ответ"
        };
        e.on_player_action(pid, json!({"text": answer})).unwrap();
        e.drain_commands();
    }

    e.on_host_action("show", json!({})).unwrap();
    let cmds = e.drain_commands();
    let owner = matching_owner.unwrap();
    let voter = if owner == "p1" { "p2" } else { "p1" };
    let buttons = guess_buttons(&cmds, voter);
    let labels: Vec<&str> = buttons
        .iter()
        .map(|b| b["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels.len(), 3);
    assert_eq!(labels.iter().filter(|&&label| label.eq_ignore_ascii_case("да")).count(), 1);
}

#[test]
fn guess_the_answer_no_answers_finishes() {
    let e = load("guess_the_answer", &["p1"], guess_config());
    e.on_start().unwrap();
    e.drain_commands();
    e.on_host_action("show", json!({})).unwrap();
    assert!(has_finish(&e.drain_commands()));
}

#[test]
fn guess_the_answer_requires_options() {
    // Questions without 3 options are skipped; an empty pool ends the round
    // with an explanatory card instead of dealing unanswerable questions.
    let e = load(
        "guess_the_answer",
        &["p1"],
        json!({"questions": [{"text": "Без вариантов?"}]}),
    );
    e.on_start().unwrap();
    let cmds = e.drain_commands();
    let card = screen_views(&cmds).last().unwrap().clone();
    assert!(card["text"].as_str().unwrap().contains("вариантами"));
    assert!(player_views(&cmds, "p1").is_empty());
    e.on_host_action("finish", json!({})).unwrap();
    assert!(has_finish(&e.drain_commands()));
}

#[test]
fn ping_pong_uses_configured_points() {
    let e = load("ping_pong", &["p1"], json!({"scoring": {"per_ping": 25}}));
    e.on_start().unwrap();
    e.drain_commands();
    e.on_player_action("p1", json!({"choice": "ping"})).unwrap();
    assert_eq!(score_cmds(&e.drain_commands()), vec![("p1".into(), 25)]);
}

fn betting_at_stake(e: &RoundEngine, _choices: &[(&str, &str)]) {
    e.on_start().unwrap();
    e.drain_commands();
}

fn sorted_scores(cmds: &[LuaCommand]) -> Vec<(String, i32)> {
    let mut s = score_cmds(cmds);
    s.sort();
    s
}

#[test]
fn betting_closest_guess_wins_bank() {
    let e = load_with_scores(
        "betting",
        &[("p1", 500), ("p2", 500), ("p3", 500)],
        json!({"question":"Test", "answer":10,"scoring": {"winner_bonus": 40}}),
    );
    betting_at_stake(&e, &[("p1", "a"), ("p2", "a"), ("p3", "b")]);

    // p1: stake 100 guess 10; p2: stake 100 guess 12; p3 (wrong side): stake 100 guess 10.
    e.on_player_action("p1", json!({"stake": 100, "guess": 10}))
        .unwrap();
    e.on_player_action("p2", json!({"stake": 100, "guess": 12}))
        .unwrap();
    e.on_player_action("p3", json!({"stake": 100, "guess": 15}))
        .unwrap();
    e.drain_commands();

    // Actual = 10, side a -> p1 wins the bank of 300 plus 40 bonus points.
    e.on_host_action("resolve", json!({"number": 10, "side": "a"}))
        .unwrap();
    assert_eq!(
        sorted_scores(&e.drain_commands()),
        vec![("p1".into(), 240), ("p2".into(), -100), ("p3".into(), -100)]
    );
    e.on_host_action("finish", json!({})).unwrap();
    assert!(has_finish(&e.drain_commands()));
}

#[test]
fn betting_tie_splits_bank() {
    let e = load_with_scores(
        "betting",
        &[("p1", 500), ("p2", 500), ("p3", 500)],
        json!({"question":"Test", "answer":10}),
    );
    betting_at_stake(&e, &[("p1", "a"), ("p2", "a"), ("p3", "b")]);
    e.on_player_action("p1", json!({"stake": 100, "guess": 9}))
        .unwrap();
    e.on_player_action("p2", json!({"stake": 100, "guess": 11}))
        .unwrap();
    e.on_player_action("p3", json!({"stake": 100, "guess": 15}))
        .unwrap();
    e.drain_commands();

    // Actual = 10: p1 and p2 equidistant -> split 300 bank (150 each); p3 loses.
    e.on_host_action("resolve", json!({"number": 10, "side": "a"}))
        .unwrap();
    assert_eq!(
        sorted_scores(&e.drain_commands()),
        vec![("p1".into(), 50), ("p2".into(), 50), ("p3".into(), -100)]
    );
}

#[test]
fn betting_exact_tie_awards_all_equal_winners() {
    let e = load_with_scores(
        "betting",
        &[("p1", 500), ("p2", 500), ("p3", 500)],
        json!({"question":"Test", "answer":3600}),
    );
    betting_at_stake(&e, &[]);
    for id in ["p1", "p2"] {
        e.on_player_action(id, json!({"stake": 100, "guess": 3600}))
            .unwrap();
    }
    e.on_player_action("p3", json!({"stake": 20, "guess": 300}))
        .unwrap();
    e.drain_commands();

    e.on_host_action("resolve", json!({})).unwrap();
    assert_eq!(
        sorted_scores(&e.drain_commands()),
        vec![("p1".into(), 10), ("p2".into(), 10), ("p3".into(), -20)]
    );
}

#[test]
fn betting_nearest_wins_without_exact_answer() {
    let e = load_with_scores(
        "betting",
        &[("p1", 500), ("p2", 500)],
        json!({"question":"Test", "answer":4}),
    );
    betting_at_stake(&e, &[("p1", "b"), ("p2", "b")]);
    e.on_player_action("p1", json!({"stake": 50, "guess": 5}))
        .unwrap();
    e.on_player_action("p2", json!({"stake": 70, "guess": 7}))
        .unwrap();
    e.drain_commands();
    e.on_host_action("resolve", json!({"number": 5, "side": "a"}))
        .unwrap();
    assert_eq!(
        sorted_scores(&e.drain_commands()),
        vec![("p1".into(), 70), ("p2".into(), -70)]
    );
}

#[test]
fn betting_stake_requires_current_balance() {
    let e = load_with_scores(
        "betting",
        &[("p1", 0), ("p2", 500)],
        json!({"question":"Test", "answer":10}),
    );
    betting_at_stake(&e, &[("p1", "a"), ("p2", "b")]);
    // p1 tries to stake 1000 with only 30 points -> clamped to 30.
    e.on_player_action("p1", json!({"stake": 1000, "guess": 10}))
        .unwrap();
    let cmds = e.drain_commands();
    assert_eq!(player_views(&cmds, "p1")[0]["type"], "betting_control");
    e.on_score_changed("p1", 30).unwrap();
    assert_eq!(player_views(&e.drain_commands(), "p1")[0]["bank"], 30);
    e.on_player_action("p1", json!({"stake":30,"guess":10}))
        .unwrap();
    let cmds = e.drain_commands();
    assert!(
        host_views(&cmds)[0]["text"]
            .as_str()
            .unwrap()
            .contains("ответ 10, ставка 30")
    );
    e.on_player_action("p2", json!({"stake": 100, "guess": 12}))
        .unwrap();
    e.drain_commands();
    // Actual 10, side a: p1 wins bank 130; p2 loses 100.
    e.on_host_action("resolve", json!({"number": 10, "side": "a"}))
        .unwrap();
    assert_eq!(
        sorted_scores(&e.drain_commands()),
        vec![("p1".into(), 100), ("p2".into(), -100)]
    );
}

fn host_views(cmds: &[LuaCommand]) -> Vec<Value> {
    cmds.iter()
        .filter_map(|c| match c {
            LuaCommand::RenderHost(v) => Some(v.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn betting_host_resolves_prepared_answer() {
    let e = load_with_scores(
        "betting",
        &[("p1", 500), ("p2", 500)],
        json!({"question":"Test", "answer":10}),
    );
    betting_at_stake(&e, &[("p1", "a"), ("p2", "b")]);
    e.on_player_action("p1", json!({"stake": 100, "guess": 10}))
        .unwrap();
    e.on_player_action("p2", json!({"stake": 100, "guess": 12}))
        .unwrap();
    e.drain_commands();

    // Host picks the winning side -> gets a number input prompt.

    // Host types the actual number as text -> resolve with the pending side.
    // Bank = 200 (both stakes); p1 guessed exactly right and takes it all.
    e.on_host_action("resolve", json!({"text": "10"})).unwrap();
    assert_eq!(
        sorted_scores(&e.drain_commands()),
        vec![("p1".into(), 100), ("p2".into(), -100)]
    );
}

#[test]
fn betting_resolve_without_bets_finishes() {
    let e = load_with_scores("betting", &[("p1", 500)], json!({}));
    betting_at_stake(&e, &[("p1", "a")]);
    // No side chosen yet: resolve with only a number must not settle the round.
    e.on_host_action("resolve", json!({"number": 10})).unwrap();
    let cmds = e.drain_commands();
    assert!(score_cmds(&cmds).is_empty());
    assert_eq!(
        host_views(&cmds).last().unwrap()["buttons"][0]["id"],
        "finish"
    );
}

#[test]
fn challenge_vote_and_host_award() {
    let e = load(
        "new_year_challenge",
        &["p1", "p2"],
        json!({"participants_per_image":2,"scoring":{"per_challenge":75}}),
    );
    e.on_start().unwrap();
    assert_eq!(
        screen_views(&e.drain_commands())[0]["image_url"],
        "builtin:snowman"
    );
    e.on_host_action("vote", json!({})).unwrap();
    e.drain_commands();
    e.on_player_action("p1", json!({"choice":"p2"})).unwrap();
    e.on_player_action("p2", json!({"choice":"p2"})).unwrap();
    e.on_host_action("end_vote", json!({})).unwrap();
    assert!(score_cmds(&e.drain_commands()).is_empty());
    e.on_player_action("p1", json!({"choice":"p1"})).unwrap();
    e.on_player_action("p2", json!({"choice":"p1"})).unwrap();
    e.on_host_action("end_vote", json!({})).unwrap();
    let cmds = e.drain_commands();
    assert!(cmds.iter().any(|command| match command {
        LuaCommand::RenderHost(view) => view["title"] == "Отметьте каждого участника",
        _ => false,
    }));
    e.on_host_action("award:p1", json!({})).unwrap();
    e.on_host_action("award:p2", json!({})).unwrap();
    assert_eq!(
        score_cmds(&e.drain_commands()),
        vec![("p1".into(), 75), ("p2".into(), 75)]
    );
}

#[test]
fn auction_host_records_bid_and_applies_double_or_loss() {
    let e = load(
        "auction",
        &["p1"],
        json!({"category": "новогодних фильмов"}),
    );
    e.on_start().unwrap();
    e.on_host_action("bid:p1", json!({})).unwrap();
    e.on_host_action("resolve", json!({"text": "75"})).unwrap();
    e.on_host_action("success", json!({})).unwrap();
    assert_eq!(score_cmds(&e.drain_commands()), vec![("p1".into(), 150)]);
    e.on_host_action("bid:p1", json!({})).unwrap();
    e.on_host_action("resolve", json!({"text": "40"})).unwrap();
    e.on_host_action("fail", json!({})).unwrap();
    assert_eq!(score_cmds(&e.drain_commands()), vec![("p1".into(), -40)]);
}

#[test]
fn truth_or_lie_queue_voting_and_manual_awards() {
    let e = load("truth_or_lie", &["p1", "p2", "p3"], json!({}));
    e.on_start().unwrap();
    let cmds = e.drain_commands();
    assert!(sounds(&cmds).contains(&"story".to_string()));

    // Find the current storyteller from the screen title.
    let title = screen_views(&cmds)[0]["title"]
        .as_str()
        .unwrap()
        .to_string();
    let storyteller = ["p1", "p2", "p3"]
        .into_iter()
        .find(|pid| {
            let idx = ["p1", "p2", "p3"].iter().position(|x| x == pid).unwrap();
            title.contains(&format!("Игрок{}", idx + 1))
        })
        .unwrap();
    let others: Vec<&str> = ["p1", "p2", "p3"]
        .into_iter()
        .filter(|p| *p != storyteller)
        .collect();

    // Voting starts before the storyteller reveals whether it was true.
    e.on_host_action("vote", json!({})).unwrap();
    let vote_cmds = e.drain_commands();
    let vote_screens = screen_views(&vote_cmds);
    let vote_text = vote_screens[0]["text"].as_str().unwrap();
    assert!(!vote_text.contains("правду"));
    assert!(!vote_text.contains("ложь"));
    assert_eq!(
        player_views(&vote_cmds, others[0])[0]["buttons"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    e.on_player_action(storyteller, json!({"choice": "story_truth"}))
        .unwrap();
    let storyteller_cmds = e.drain_commands();
    assert!(screen_views(&storyteller_cmds).is_empty());

    // Storyteller's own vote is ignored.
    e.on_player_action(storyteller, json!({"choice": "truth"}))
        .unwrap();
    assert!(player_views(&e.drain_commands(), storyteller).is_empty());

    // One voter says truth, other says lie.
    e.on_player_action(others[0], json!({"choice": "truth"}))
        .unwrap();
    e.on_player_action(others[1], json!({"choice": "lie"}))
        .unwrap();
    e.drain_commands();

    // Host reveals truth -> only the truth voter scores.
    e.on_host_action("result", json!({})).unwrap();
    let cmds = e.drain_commands();
    assert_eq!(score_cmds(&cmds), vec![(others[0].to_string(), 50)]);
    assert!(sounds(&cmds).contains(&"reveal".to_string()));
    assert!(
        screen_views(&cmds)[0]["title"]
            .as_str()
            .unwrap()
            .contains("Рассказчик говорит: правду")
    );
    assert_eq!(host_views(&cmds)[0]["buttons"][0]["id"], "next");

    // Manual +/- awards work in award phase.
    e.on_host_action(&format!("plus:{storyteller}"), json!({}))
        .unwrap();
    assert_eq!(
        score_cmds(&e.drain_commands()),
        vec![(storyteller.to_string(), 50)]
    );
    e.on_host_action(&format!("minus:{storyteller}"), json!({}))
        .unwrap();
    assert_eq!(
        score_cmds(&e.drain_commands()),
        vec![(storyteller.to_string(), -50)]
    );

    // Advance through the whole queue, then finish.
    for _ in 0..3 {
        e.on_host_action("vote", json!({})).unwrap();
        let cmds = e.drain_commands();
        let owner_view = ["p1", "p2", "p3"]
            .into_iter()
            .find(|pid| player_views(&cmds, pid).is_empty())
            .unwrap();
        let storyteller = owner_view;
        e.on_player_action(storyteller, json!({"choice": "story_truth"}))
            .unwrap();
        e.drain_commands();
        e.on_host_action("result", json!({})).unwrap();
        e.drain_commands();
        e.on_host_action("next", json!({})).unwrap();
        e.drain_commands();
    }
    e.on_host_action("finish", json!({})).unwrap();
    assert!(has_finish(&e.drain_commands()));
}

#[test]
fn truth_or_lie_manual_only_without_voting() {
    let e = load("truth_or_lie", &["p1", "p2"], json!({"voting": false}));
    e.on_start().unwrap();
    e.drain_commands();
    // Voting disabled: "vote" action does nothing.
    e.on_host_action("vote", json!({})).unwrap();
    assert!(!e.drain_commands().is_empty());
    // Manual award still works during story.
    e.on_host_action("plus:p1", json!({})).unwrap();
    assert_eq!(score_cmds(&e.drain_commands()), vec![("p1".into(), 50)]);
}

#[test]
fn word_blitz_elimination_and_last_standing_bonus() {
    let e = load("word_blitz", &["p1", "p2", "p3"], json!({}));
    e.on_start().unwrap();
    let cmds = e.drain_commands();
    assert!(sounds(&cmds).contains(&"tick".to_string()));
    let grid = screen_views(&cmds)[0].clone();
    assert_eq!(grid["type"], "player_list");
    assert_eq!(grid["players"].as_array().unwrap().len(), 3);

    // Eliminate p1: grid updates.
    e.on_host_action("out:p1", json!({})).unwrap();
    let cmds = e.drain_commands();
    assert!(sounds(&cmds).contains(&"fail".to_string()));
    let grid = screen_views(&cmds)[0].clone();
    let p1 = grid["players"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "p1")
        .unwrap();
    assert_eq!(p1["is_active"], false);
    // Duplicate elimination is ignored.
    e.on_host_action("out:p1", json!({})).unwrap();
    assert!(score_cmds(&e.drain_commands()).is_empty());

    // Eliminate p2 -> p3 is last standing and gets the bonus.
    e.on_host_action("out:p2", json!({})).unwrap();
    let cmds = e.drain_commands();
    assert_eq!(score_cmds(&cmds), vec![("p3".into(), 300)]);
    assert!(sounds(&cmds).contains(&"win".to_string()));

    e.on_host_action("finish", json!({})).unwrap();
    assert!(has_finish(&e.drain_commands()));
}

#[test]
fn word_blitz_host_controls_pace_without_timers() {
    let e = load("word_blitz", &["p1", "p2"], json!({}));
    e.on_start().unwrap();
    e.drain_commands();
    // The old "reset" (timer restart) action is gone — it must be a no-op.
    e.on_host_action("reset", json!({})).unwrap();
    assert!(e.drain_commands().is_empty());
}
