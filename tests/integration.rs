//! End-to-end integration tests against a live server + PostgreSQL.
//!
//! These tests are `#[ignore]` by default because they need infrastructure:
//!   1. `podman compose -f compose.yaml up -d`   (PostgreSQL)
//!   2. `cargo run`                              (server on :8090, see .env)
//!   3. `cargo test -- --ignored`
//!
//! Override the target with `FUNNYGOON_TEST_URL` (default http://localhost:8090).

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

fn base() -> String {
    std::env::var("FUNNYGOON_TEST_URL").unwrap_or_else(|_| "http://localhost:8090".into())
}

fn ws_base() -> String {
    base()
        .replace("http://", "ws://")
        .replace("https://", "wss://")
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap()
}

async fn post(path: &str, body: Value, token: Option<&str>) -> Value {
    let mut req = client().post(format!("{}{}", base(), path)).json(&body);
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let resp = req.send().await.expect("request failed");
    assert!(
        resp.status().is_success(),
        "POST {path} -> {}",
        resp.status()
    );
    resp.json().await.unwrap()
}

async fn get(path: &str, token: Option<&str>) -> Value {
    let mut req = client().get(format!("{}{}", base(), path));
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let resp = req.send().await.expect("request failed");
    assert!(
        resp.status().is_success(),
        "GET {path} -> {}",
        resp.status()
    );
    resp.json().await.unwrap()
}

async fn new_host(name: &str) -> String {
    let v = post("/api/hosts", json!({ "display_name": name }), None).await;
    v["token"].as_str().unwrap().to_string()
}

/// Open a room with a single-round ping_pong game and one joined player.
async fn setup_room() -> (String, String, String, String) {
    let room = setup_room_with("ping_pong", json!({}), 1).await;
    let (pid, ptoken) = room.players.into_iter().next().unwrap();
    (room.token, room.code, pid, ptoken)
}

struct Room {
    token: String,
    code: String,
    /// (player_id, reconnect_token) per joined player.
    players: Vec<(String, String)>,
}

/// Open a room with a custom single-round game and `n` joined players.
async fn setup_room_with(module: &str, config: Value, n: usize) -> Room {
    let token = new_host("integration").await;
    let slug = format!("it-{}", uuid::Uuid::new_v4());
    let game = post(
        "/api/games",
        json!({ "slug": slug, "title": "IT", "rounds": [{ "module": module, "config": config }] }),
        Some(&token),
    )
    .await;
    let gid = game["id"].as_str().unwrap();
    let session = post("/api/sessions", json!({ "game_id": gid }), Some(&token)).await;
    let code = session["room_code"].as_str().unwrap().to_string();
    let mut players = Vec::new();
    for i in 0..n {
        let player = post(
            &format!("/api/sessions/{code}/join"),
            json!({ "name": format!("Тест{}", i + 1), "emoji": "🤖" }),
            None,
        )
        .await;
        players.push((
            player["player"]["id"].as_str().unwrap().to_string(),
            player["reconnect_token"].as_str().unwrap().to_string(),
        ));
    }
    Room {
        token,
        code,
        players,
    }
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn rest_game_and_session_lifecycle() {
    let token = new_host("rest-test").await;
    let slug = format!("rest-{}", uuid::Uuid::new_v4());

    // Game CRUD
    let game = post(
        "/api/games",
        json!({ "slug": slug, "title": "Тест", "rounds": [{ "module": "ping_pong" }], "is_public": true }),
        Some(&token),
    )
    .await;
    let gid = game["id"].as_str().unwrap().to_string();
    assert_eq!(game["slug"], slug);

    let patched = client()
        .patch(format!("{}/api/games/{gid}", base()))
        .bearer_auth(&token)
        .json(&json!({ "description": "обновлено" }))
        .send()
        .await
        .unwrap();
    assert!(patched.status().is_success());

    // Session lifecycle
    let session = post("/api/sessions", json!({ "game_id": gid }), Some(&token)).await;
    let code = session["room_code"].as_str().unwrap().to_string();
    let player = post(
        &format!("/api/sessions/{code}/join"),
        json!({ "name": "Аня", "emoji": "🦊" }),
        None,
    )
    .await;
    let pid = player["player"]["id"].as_str().unwrap();

    // Lobby score adjust
    let adj = post(
        &format!("/api/sessions/{code}/players/{pid}/score"),
        json!({ "delta": 50 }),
        Some(&token),
    )
    .await;
    assert_eq!(adj["score"], 50);

    // Start -> finish
    let started = post(
        &format!("/api/sessions/{code}/start"),
        json!({}),
        Some(&token),
    )
    .await;
    assert_eq!(started["status"], "running");
    let finished = post(
        &format!("/api/sessions/{code}/finish"),
        json!({}),
        Some(&token),
    )
    .await;
    assert_eq!(finished["status"], "finished");
    assert!(finished["state"]["final_scores"].is_array());

    // History contains the session
    let history = get("/api/sessions", Some(&token)).await;
    assert!(
        history
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["room_code"] == code)
    );

    // Cleanup game
    let del = client()
        .delete(format!("{}/api/games/{gid}", base()))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(del.status(), 204);
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn auth_is_enforced() {
    let resp = client()
        .post(format!("{}/api/games", base()))
        .json(&json!({ "slug": "x", "title": "x" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 401);
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn websocket_ping_pong_round_flow() {
    let (token, code, pid, ptoken) = setup_room().await;

    let screen_url = format!("{}/ws/{code}?role=screen", ws_base());
    let player_url = format!(
        "{}/ws/{code}?role=player&player_id={pid}&token={ptoken}",
        ws_base()
    );
    let host_url = format!("{}/ws/{code}?role=host&token={token}", ws_base());

    let (mut screen, _) = tokio_tungstenite::connect_async(&screen_url).await.unwrap();
    let (mut player, _) = tokio_tungstenite::connect_async(&player_url).await.unwrap();
    let (mut host, _) = tokio_tungstenite::connect_async(&host_url).await.unwrap();

    // Start the game; the ping_pong round renders to screen + players.
    post(
        &format!("/api/sessions/{code}/start"),
        json!({}),
        Some(&token),
    )
    .await;

    // Screen should receive a render with the round title.
    let screen_render = recv_matching(&mut screen, |v| {
        v["type"] == "render" && v["target"] == "screen"
    })
    .await;
    assert_eq!(screen_render["view"]["title"], "Пинг-понг");

    // Player sends a ping action -> Lua replies "Понг!" + add_score(10).
    player
        .send(Message::Text(
            json!({ "type": "player_action", "payload": { "action": "ping" } })
                .to_string()
                .into(),
        ))
        .await
        .unwrap();

    let pong = recv_matching(&mut player, |v| {
        v["type"] == "render" && v["target"] == "player" && v["view"]["title"] == "Понг!"
    })
    .await;
    assert!(pong["view"]["text"].as_str().unwrap().contains("Пинг"));

    // Scores broadcast reflects +10.
    let scores = recv_matching(&mut screen, |v| v["type"] == "scores").await;
    let me = scores["scores"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["player_id"] == pid)
        .unwrap();
    assert_eq!(me["score"], 10);

    // Host finishes the round -> game completes.
    host.send(Message::Text(
        json!({ "type": "host_action", "action": "finish" })
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    let completed = recv_matching(&mut screen, |v| {
        v["type"] == "round" && v["event"] == "completed"
    })
    .await;
    assert_eq!(completed["total"], 1);

    // Finish the session via REST.
    let finished = post(
        &format!("/api/sessions/{code}/finish"),
        json!({}),
        Some(&token),
    )
    .await;
    assert_eq!(finished["status"], "finished");
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn websocket_rejects_bad_host_token() {
    let (_token, code, _pid, _ptoken) = setup_room().await;
    let url = format!("{}/ws/{code}?role=host&token=invalid", ws_base());
    let result = tokio_tungstenite::connect_async(&url).await;
    assert!(result.is_err(), "bad host token should be rejected");
}

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect_player(code: &str, pid: &str, ptoken: &str) -> Ws {
    let url = format!(
        "{}/ws/{code}?role=player&player_id={pid}&token={ptoken}",
        ws_base()
    );
    tokio_tungstenite::connect_async(&url).await.unwrap().0
}

async fn connect_host(code: &str, token: &str) -> Ws {
    let url = format!("{}/ws/{code}?role=host&token={token}", ws_base());
    tokio_tungstenite::connect_async(&url).await.unwrap().0
}

async fn connect_screen(code: &str) -> Ws {
    let url = format!("{}/ws/{code}?role=screen", ws_base());
    tokio_tungstenite::connect_async(&url).await.unwrap().0
}

async fn send_json(ws: &mut Ws, v: Value) {
    ws.send(Message::Text(v.to_string().into())).await.unwrap();
}

async fn player_action(ws: &mut Ws, payload: Value) {
    send_json(ws, json!({ "type": "player_action", "payload": payload })).await;
}

async fn host_action(ws: &mut Ws, action: &str, payload: Value) {
    send_json(
        ws,
        json!({ "type": "host_action", "action": action, "payload": payload }),
    )
    .await;
}

fn score_of(scores: &Value, pid: &str) -> i64 {
    scores["scores"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["player_id"] == pid)
        .unwrap()["score"]
        .as_i64()
        .unwrap()
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn websocket_funniest_answer_flow() {
    let room = setup_room_with(
        "funniest_answer",
        json!({ "question": "Тестовый вопрос?" }),
        2,
    )
    .await;
    let (p1, t1) = &room.players[0];
    let (p2, t2) = &room.players[1];

    let mut screen = connect_screen(&room.code).await;
    let mut host = connect_host(&room.code, &room.token).await;
    let mut ws1 = connect_player(&room.code, p1, t1).await;
    let mut ws2 = connect_player(&room.code, p2, t2).await;

    post(
        &format!("/api/sessions/{}/start", room.code),
        json!({}),
        Some(&room.token),
    )
    .await;
    let render = recv_matching(&mut screen, |v| {
        v["type"] == "render" && v["target"] == "screen"
    })
    .await;
    assert_eq!(render["view"]["text"], "Тестовый вопрос?");

    player_action(&mut ws1, json!({ "text": "шутка1" })).await;
    recv_matching(&mut ws1, |v| {
        v["type"] == "render" && v["view"]["title"] == "Ответ принят!"
    })
    .await;
    player_action(&mut ws2, json!({ "text": "шутка2" })).await;
    recv_matching(&mut ws2, |v| {
        v["type"] == "render" && v["view"]["title"] == "Ответ принят!"
    })
    .await;

    host_action(&mut host, "show", json!({})).await;
    let answers = recv_matching(&mut screen, |v| {
        v["type"] == "render" && v["view"]["title"] == "Ответы игроков"
    })
    .await;
    assert_eq!(answers["view"]["text"], "1. шутка1\n\n2. шутка2");
    host_action(&mut host, "vote", json!({})).await;

    // p1 must not see their own answer among voting options.
    let vote_view = recv_matching(&mut ws1, |v| {
        v["type"] == "render" && v["view"]["type"] == "button_grid"
    })
    .await;
    let buttons = vote_view["view"]["buttons"].as_array().unwrap();
    assert_eq!(buttons.len(), 1);
    assert_eq!(buttons[0]["id"].as_str().unwrap(), p2);

    player_action(&mut ws1, json!({ "choice": p2 })).await;
    recv_matching(&mut ws1, |v| {
        v["type"] == "render" && v["view"]["title"] == "Голос принят!"
    })
    .await;
    host_action(&mut host, "end_vote", json!({})).await;

    let scores = recv_matching(&mut screen, |v| {
        v["type"] == "scores" && score_of(v, p2) == 100
    })
    .await;
    assert_eq!(score_of(&scores, p1), 0);

    host_action(&mut host, "finish", json!({})).await;
    recv_matching(&mut screen, |v| {
        v["type"] == "round" && v["event"] == "completed"
    })
    .await;
    let finished = post(
        &format!("/api/sessions/{}/finish", room.code),
        json!({}),
        Some(&room.token),
    )
    .await;
    assert_eq!(finished["status"], "finished");
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn websocket_guess_the_answer_flow() {
    let room = setup_room_with(
        "guess_the_answer",
        json!({ "questions": [
            { "text": "Вопрос А?", "options": ["а1", "а2", "а3"] },
            { "text": "Вопрос Б?", "options": ["б1", "б2", "б3"] }
        ] }),
        2,
    )
    .await;
    let (p1, t1) = &room.players[0];
    let (p2, t2) = &room.players[1];

    let mut screen = connect_screen(&room.code).await;
    let mut host = connect_host(&room.code, &room.token).await;
    let mut ws1 = connect_player(&room.code, p1, t1).await;
    let mut ws2 = connect_player(&room.code, p2, t2).await;

    post(
        &format!("/api/sessions/{}/start", room.code),
        json!({}),
        Some(&room.token),
    )
    .await;

    // Round title arrives with the started event.
    let started = recv_matching(&mut screen, |v| {
        v["type"] == "round" && v["event"] == "started"
    })
    .await;
    assert_eq!(started["title"], "Угадай, что ответил(а)");

    // Each player receives a text_input with a unique prompt.
    let in1 = recv_matching(&mut ws1, |v| {
        v["type"] == "render" && v["view"]["type"] == "text_input"
    })
    .await;
    let in2 = recv_matching(&mut ws2, |v| {
        v["type"] == "render" && v["view"]["type"] == "text_input"
    })
    .await;
    assert_ne!(in1["view"]["prompt"], in2["view"]["prompt"]);

    player_action(&mut ws1, json!({ "text": "ответ1" })).await;
    recv_matching(&mut ws1, |v| {
        v["type"] == "render" && v["view"]["title"] == "Ответ принят!"
    })
    .await;
    player_action(&mut ws2, json!({ "text": "ответ2" })).await;
    recv_matching(&mut ws2, |v| {
        v["type"] == "render" && v["view"]["title"] == "Ответ принят!"
    })
    .await;

    host_action(&mut host, "show", json!({})).await;

    // Everyone but the answer's owner gets 4 options including the real answer.
    let options = recv_matching(&mut ws2, |v| {
        v["type"] == "render" && v["view"]["type"] == "button_grid"
    })
    .await;
    let buttons = options["view"]["buttons"].as_array().unwrap();
    assert_eq!(buttons.len(), 4);
    let correct = buttons
        .iter()
        .find(|b| b["label"] == "ответ1")
        .expect("real answer among options");
    let correct_id = correct["id"].as_str().unwrap();

    // The owner does not vote.
    player_action(&mut ws1, json!({ "choice": correct_id })).await;
    player_action(&mut ws2, json!({ "choice": correct_id })).await;
    recv_matching(&mut ws2, |v| {
        v["type"] == "render" && v["view"]["title"] == "Выбор принят!"
    })
    .await;

    // Reveal auto-awards the correct guesser.
    host_action(&mut host, "reveal", json!({})).await;
    let scores = recv_matching(&mut screen, |v| {
        v["type"] == "scores" && score_of(v, p2) == 100
    })
    .await;
    assert_eq!(score_of(&scores, p1), 0);
    let revealed = recv_matching(&mut screen, |v| {
        v["type"] == "render"
            && v["view"]["text"].as_str().unwrap_or("").contains("ответ1")
            && v["view"]["title"]
                .as_str()
                .unwrap_or("")
                .contains("ответил")
    })
    .await;
    assert!(
        revealed["view"]["text"]
            .as_str()
            .unwrap()
            .contains("Угадали: 1")
    );
    host_action(&mut host, "next", json!({})).await;
    host_action(&mut host, "reveal", json!({})).await;
    host_action(&mut host, "next", json!({})).await;
    host_action(&mut host, "finish", json!({})).await;
    recv_matching(&mut screen, |v| {
        v["type"] == "round" && v["event"] == "completed"
    })
    .await;
    post(
        &format!("/api/sessions/{}/finish", room.code),
        json!({}),
        Some(&room.token),
    )
    .await;
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn websocket_betting_flow() {
    let room = setup_room_with("betting", json!({}), 2).await;
    let (p1, t1) = &room.players[0];
    let (p2, t2) = &room.players[1];

    let mut screen = connect_screen(&room.code).await;
    let mut host = connect_host(&room.code, &room.token).await;
    let mut ws1 = connect_player(&room.code, p1, t1).await;
    let mut ws2 = connect_player(&room.code, p2, t2).await;

    post(
        &format!("/api/sessions/{}/start", room.code),
        json!({}),
        Some(&room.token),
    )
    .await;
    recv_matching(&mut ws1, |v| {
        v["type"] == "render" && v["view"]["type"] == "button_grid"
    })
    .await;

    player_action(&mut ws1, json!({ "choice": "a" })).await;
    player_action(&mut ws2, json!({ "choice": "b" })).await;
    recv_matching(&mut ws2, |v| {
        v["type"] == "render" && v["view"]["title"] == "Выбор принят!"
    })
    .await;

    host_action(&mut host, "stake", json!({})).await;
    recv_matching(&mut ws1, |v| {
        v["type"] == "render" && v["view"]["type"] == "betting_control"
    })
    .await;
    // Host now gets side buttons instead of a bare resolve button.
    recv_matching(&mut host, |v| {
        v["type"] == "render"
            && v["view"]["type"] == "button_grid"
            && v["view"]["buttons"][0]["id"] == "side:a"
    })
    .await;

    player_action(&mut ws1, json!({ "stake": 10, "guess": 10 })).await;
    recv_matching(&mut ws1, |v| {
        v["type"] == "render" && v["view"]["title"] == "Ставка принята!"
    })
    .await;
    player_action(&mut ws2, json!({ "stake": 10, "guess": 15 })).await;
    recv_matching(&mut ws2, |v| {
        v["type"] == "render" && v["view"]["title"] == "Ставка принята!"
    })
    .await;

    host_action(&mut host, "resolve", json!({ "number": 10, "side": "a" })).await;
    // p1 wins the 20-point bank; p2 loses their 10 stake.
    recv_matching(&mut screen, |v| {
        v["type"] == "scores" && score_of(v, p1) == 20 && score_of(v, p2) == -10
    })
    .await;

    host_action(&mut host, "finish", json!({})).await;
    recv_matching(&mut screen, |v| {
        v["type"] == "round" && v["event"] == "completed"
    })
    .await;
    post(
        &format!("/api/sessions/{}/finish", room.code),
        json!({}),
        Some(&room.token),
    )
    .await;
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn websocket_truth_or_lie_flow() {
    let room = setup_room_with("truth_or_lie", json!({}), 2).await;
    let (p1, t1) = &room.players[0];
    let (p2, t2) = &room.players[1];

    let mut screen = connect_screen(&room.code).await;
    let mut host = connect_host(&room.code, &room.token).await;
    let mut ws1 = connect_player(&room.code, p1, t1).await;
    let mut ws2 = connect_player(&room.code, p2, t2).await;

    post(
        &format!("/api/sessions/{}/start", room.code),
        json!({}),
        Some(&room.token),
    )
    .await;
    // The shuffled queue picks a storyteller; the other player votes.
    // play_sound precedes render_screen in show_story, so catch it first.
    recv_matching(&mut screen, |v| {
        v["type"] == "sound" && v["name"] == "story"
    })
    .await;
    let story = recv_matching(&mut screen, |v| {
        v["type"] == "render"
            && v["view"]["type"] == "text_display"
            && v["view"]["title"]
                .as_str()
                .is_some_and(|t| t.starts_with("Рассказывает: "))
    })
    .await;
    let title = story["view"]["title"].as_str().unwrap();
    let (voter_ws, voter_id, storyteller_ws, storyteller_id) = if title.contains("Тест1") {
        (&mut ws2, p2, &mut ws1, p1)
    } else {
        (&mut ws1, p1, &mut ws2, p2)
    };

    host_action(&mut host, "vote", json!({})).await;
    recv_matching(voter_ws, |v| {
        v["type"] == "render" && v["view"]["type"] == "button_grid"
    })
    .await;
    player_action(voter_ws, json!({ "choice": "truth" })).await;
    recv_matching(voter_ws, |v| {
        v["type"] == "render" && v["view"]["title"] == "Голос принят!"
    })
    .await;
    // The storyteller's vote must be ignored.
    player_action(storyteller_ws, json!({ "choice": "truth" })).await;

    host_action(&mut host, "truth", json!({})).await;
    recv_matching(&mut screen, |v| {
        v["type"] == "sound" && v["name"] == "reveal"
    })
    .await;
    let scores = recv_matching(&mut screen, |v| {
        v["type"] == "scores" && score_of(v, voter_id) == 50
    })
    .await;
    assert_eq!(score_of(&scores, storyteller_id), 0);

    // Manual award from the host remote works in the award phase.
    host_action(&mut host, &format!("plus:{storyteller_id}"), json!({})).await;
    recv_matching(&mut screen, |v| {
        v["type"] == "scores" && score_of(v, storyteller_id) == 50
    })
    .await;

    // Advance to the second storyteller, then finish the round.
    host_action(&mut host, "next", json!({})).await;
    recv_matching(&mut screen, |v| {
        v["type"] == "render" && v["view"]["text"] == "История 2 из 2. Правда или ложь?"
    })
    .await;
    host_action(&mut host, "next", json!({})).await;
    recv_matching(&mut screen, |v| {
        v["type"] == "render" && v["view"]["title"] == "Раунд окончен"
    })
    .await;
    host_action(&mut host, "finish", json!({})).await;
    recv_matching(&mut screen, |v| {
        v["type"] == "round" && v["event"] == "completed"
    })
    .await;
    post(
        &format!("/api/sessions/{}/finish", room.code),
        json!({}),
        Some(&room.token),
    )
    .await;
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn websocket_word_blitz_flow() {
    let room = setup_room_with("word_blitz", json!({}), 3).await;
    let (p1, t1) = &room.players[0];
    let (p2, t2) = &room.players[1];
    let (p3, t3) = &room.players[2];

    let mut screen = connect_screen(&room.code).await;
    let mut host = connect_host(&room.code, &room.token).await;
    let mut ws1 = connect_player(&room.code, p1, t1).await;
    let _ws2 = connect_player(&room.code, p2, t2).await;
    let _ws3 = connect_player(&room.code, p3, t3).await;

    post(
        &format!("/api/sessions/{}/start", room.code),
        json!({}),
        Some(&room.token),
    )
    .await;
    // Phones stay idle; the TV shows the alive grid.
    recv_matching(&mut ws1, |v| {
        v["type"] == "render" && v["view"]["title"] == "Словесный блиц"
    })
    .await;
    let grid = recv_matching(&mut screen, |v| {
        v["type"] == "render" && v["view"]["type"] == "player_list"
    })
    .await;
    assert!(
        grid["view"]["players"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["is_active"] == true)
    );
    recv_matching(&mut screen, |v| v["type"] == "sound" && v["name"] == "tick").await;

    host_action(&mut host, &format!("out:{p2}"), json!({})).await;
    recv_matching(&mut screen, |v| v["type"] == "sound" && v["name"] == "fail").await;
    // Duplicate elimination is ignored (no second fail sound before win).
    host_action(&mut host, &format!("out:{p2}"), json!({})).await;
    host_action(&mut host, &format!("out:{p3}"), json!({})).await;

    // Last standing gets the survivor bonus.
    let scores = recv_matching(&mut screen, |v| {
        v["type"] == "scores" && score_of(v, p1) == 300
    })
    .await;
    assert_eq!(score_of(&scores, p2), 0);
    assert_eq!(score_of(&scores, p3), 0);
    recv_matching(&mut screen, |v| v["type"] == "sound" && v["name"] == "win").await;

    host_action(&mut host, "finish", json!({})).await;
    recv_matching(&mut screen, |v| {
        v["type"] == "round" && v["event"] == "completed"
    })
    .await;
    post(
        &format!("/api/sessions/{}/finish", room.code),
        json!({}),
        Some(&room.token),
    )
    .await;
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn room_capacity_is_enforced() {
    // Default MAX_PLAYERS is 12; the 13th join must be rejected with 409.
    let room = setup_room_with("ping_pong", json!({}), 12).await;
    let resp = client()
        .post(format!("{}/api/sessions/{}/join", base(), room.code))
        .json(&json!({ "name": "Лишний", "emoji": "🚫" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 409);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["error"]["message"], "room is full");

    // A kick frees a slot and joining works again.
    let (pid, _) = &room.players[0];
    let resp = client()
        .delete(format!(
            "{}/api/sessions/{}/players/{pid}",
            base(),
            room.code
        ))
        .bearer_auth(&room.token)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 204);
    post(
        &format!("/api/sessions/{}/join", room.code),
        json!({ "name": "Новый", "emoji": "✅" }),
        None,
    )
    .await;
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn websocket_message_throttle() {
    let room = setup_room_with("ping_pong", json!({}), 1).await;
    let (pid, ptoken) = &room.players[0];
    let mut ws = connect_player(&room.code, pid, ptoken).await;

    // Default WS_RATE_PER_SEC=10 → burst 20; flooding must trip the throttle.
    for _ in 0..40 {
        send_json(&mut ws, json!({ "type": "ping" })).await;
    }
    recv_matching(&mut ws, |v| {
        v["type"] == "error"
            && v["message"]
                .as_str()
                .is_some_and(|m| m.contains("rate limited"))
    })
    .await;

    // The connection stays usable after the bucket refills.
    tokio::time::sleep(Duration::from_millis(300)).await;
    send_json(&mut ws, json!({ "type": "ping" })).await;
    recv_matching(&mut ws, |v| v["type"] == "pong").await;
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn metrics_endpoint_reports_activity() {
    let before = client()
        .get(format!("{}/metrics", base()))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let counter = |text: &str, name: &str| -> u64 {
        text.lines()
            .find(|l| l.starts_with(&format!("{name} ")))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    };

    let room = setup_room_with("ping_pong", json!({}), 1).await;
    let after = client()
        .get(format!("{}/metrics", base()))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(
        counter(&after, "funnygoon_sessions_created_total")
            > counter(&before, "funnygoon_sessions_created_total")
    );
    assert!(
        counter(&after, "funnygoon_players_joined_total")
            > counter(&before, "funnygoon_players_joined_total")
    );
    assert!(counter(&after, "funnygoon_rooms") >= 1);
    assert!(after.contains("# TYPE funnygoon_ws_connections gauge"));

    post(
        &format!("/api/sessions/{}/finish", room.code),
        json!({}),
        Some(&room.token),
    )
    .await;
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn lobby_connect_gets_state_snapshot() {
    let room = setup_room_with("ping_pong", json!({}), 1).await;
    let (pid, ptoken) = &room.players[0];

    // Before the game starts there is no runtime actor; each role must still
    // receive a lobby snapshot with the current roster on connect.
    let mut screen = connect_screen(&room.code).await;
    let state = recv_matching(&mut screen, |v| v["type"] == "state").await;
    assert_eq!(state["role"], "screen");
    assert_eq!(state["view"]["status"], "lobby");
    assert_eq!(state["view"]["scores"][0]["player_id"], pid.as_str());

    let mut host = connect_host(&room.code, &room.token).await;
    let state = recv_matching(&mut host, |v| v["type"] == "state").await;
    assert_eq!(state["role"], "host");
    assert_eq!(state["view"]["status"], "lobby");

    let mut player = connect_player(&room.code, pid, ptoken).await;
    let state = recv_matching(&mut player, |v| v["type"] == "state").await;
    assert_eq!(state["role"], "player");
    assert_eq!(state["view"]["status"], "lobby");

    post(
        &format!("/api/sessions/{}/finish", room.code),
        json!({}),
        Some(&room.token),
    )
    .await;
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn reconnect_mid_round_gets_snapshot_and_keeps_playing() {
    let room = setup_room_with("ping_pong", json!({}), 1).await;
    let (pid, ptoken) = &room.players[0];

    let mut screen = connect_screen(&room.code).await;
    let mut host = connect_host(&room.code, &room.token).await;
    let mut ws = connect_player(&room.code, pid, ptoken).await;
    post(
        &format!("/api/sessions/{}/start", room.code),
        json!({}),
        Some(&room.token),
    )
    .await;
    recv_matching(&mut ws, |v| {
        v["type"] == "render" && v["view"]["type"] == "button_grid"
    })
    .await;
    player_action(&mut ws, json!({ "action": "ping" })).await;
    recv_matching(&mut screen, |v| {
        v["type"] == "scores" && score_of(v, pid) == 10
    })
    .await;

    // Simulate a phone screen-lock: drop the socket, reconnect with the same
    // credentials, and expect a state snapshot with the preserved score.
    ws.close(None).await.unwrap();
    let mut ws2 = connect_player(&room.code, pid, ptoken).await;
    let state = recv_matching(&mut ws2, |v| v["type"] == "state").await;
    assert_eq!(state["view"]["status"], "running");
    assert_eq!(state["view"]["module"], "ping_pong");
    assert_eq!(state["view"]["scores"][0]["score"], 10);

    // The reconnected socket keeps playing and scoring.
    player_action(&mut ws2, json!({ "action": "ping" })).await;
    recv_matching(&mut screen, |v| {
        v["type"] == "scores" && score_of(v, pid) == 20
    })
    .await;
    host_action(&mut host, "finish", json!({})).await;
    recv_matching(&mut screen, |v| {
        v["type"] == "round" && v["event"] == "completed"
    })
    .await;
    post(
        &format!("/api/sessions/{}/finish", room.code),
        json!({}),
        Some(&room.token),
    )
    .await;
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn many_concurrent_rooms_load_smoke() {
    // 15 rooms × 2 players, all running ping_pong concurrently. Each room's
    // sockets must stay isolated: pings only score in their own room.
    const ROOMS: usize = 15;
    let mut rooms = Vec::new();
    for _ in 0..ROOMS {
        rooms.push(setup_room_with("ping_pong", json!({}), 2).await);
    }
    let mut screens = Vec::new();
    let mut players = Vec::new();
    for room in &rooms {
        screens.push(connect_screen(&room.code).await);
        let (pid, ptoken) = &room.players[0];
        players.push(connect_player(&room.code, pid, ptoken).await);
        post(
            &format!("/api/sessions/{}/start", room.code),
            json!({}),
            Some(&room.token),
        )
        .await;
    }
    for ws in &mut players {
        recv_matching(ws, |v| {
            v["type"] == "render" && v["view"]["type"] == "button_grid"
        })
        .await;
    }
    // Every first player pings 3 times.
    for ws in &mut players {
        for _ in 0..3 {
            player_action(ws, json!({ "action": "ping" })).await;
        }
    }
    // Each room's screen sees exactly its own player's 30 points.
    for (room, screen) in rooms.iter().zip(screens.iter_mut()) {
        let (pid, _) = &room.players[0];
        let scores =
            recv_matching(screen, |v| v["type"] == "scores" && score_of(v, pid) == 30).await;
        let (pid2, _) = &room.players[1];
        assert_eq!(score_of(&scores, pid2), 0);
    }
    for room in &rooms {
        post(
            &format!("/api/sessions/{}/finish", room.code),
            json!({}),
            Some(&room.token),
        )
        .await;
    }
}

#[tokio::test]
#[ignore = "requires running server + Postgres"]
async fn websocket_prev_round_rolls_back_scores() {
    let token = new_host("prev-round").await;
    let slug = format!("prev-{}", uuid::Uuid::new_v4());
    let game = post(
        "/api/games",
        json!({ "slug": slug, "title": "Назад", "rounds": [
            { "module": "ping_pong" },
            { "module": "ping_pong" }
        ] }),
        Some(&token),
    )
    .await;
    let gid = game["id"].as_str().unwrap();
    let session = post("/api/sessions", json!({ "game_id": gid }), Some(&token)).await;
    let code = session["room_code"].as_str().unwrap().to_string();
    let player = post(
        &format!("/api/sessions/{code}/join"),
        json!({ "name": "Тест1", "emoji": "🤖" }),
        None,
    )
    .await;
    let pid = player["player"]["id"].as_str().unwrap().to_string();
    let ptoken = player["reconnect_token"].as_str().unwrap();

    let mut screen = connect_screen(&code).await;
    let mut host = connect_host(&code, &token).await;
    let mut ws1 = connect_player(&code, &pid, ptoken).await;

    post(
        &format!("/api/sessions/{code}/start"),
        json!({}),
        Some(&token),
    )
    .await;
    let started = recv_matching(&mut screen, |v| {
        v["type"] == "round" && v["event"] == "started"
    })
    .await;
    assert_eq!(started["index"], 1);
    assert_eq!(started["total"], 2);
    assert_eq!(started["title"], "Пинг-понг");

    // Score in round 1, finish it, land in round 2 with the score carried over.
    post(
        &format!("/api/sessions/{code}/players/{pid}/score"),
        json!({ "delta": 150 }),
        Some(&token),
    )
    .await;
    recv_matching(&mut screen, |v| {
        v["type"] == "scores" && score_of(v, &pid) == 150
    })
    .await;
    host_action(&mut host, "finish", json!({})).await;
    recv_matching(&mut screen, |v| {
        v["type"] == "round" && v["event"] == "started" && v["index"] == 2
    })
    .await;

    // Going back restarts round 1 and rolls its awards back.
    host_action(&mut host, "prev_round", json!({})).await;
    recv_matching(&mut screen, |v| {
        v["type"] == "scores" && score_of(v, &pid) == 0
    })
    .await;
    let back = recv_matching(&mut screen, |v| {
        v["type"] == "round" && v["event"] == "started" && v["index"] == 1
    })
    .await;
    assert_eq!(back["title"], "Пинг-понг");
    // The player is back on the fresh round's controller.
    recv_matching(&mut ws1, |v| {
        v["type"] == "render" && v["view"]["type"] == "button_grid"
    })
    .await;

    post(
        &format!("/api/sessions/{code}/finish"),
        json!({}),
        Some(&token),
    )
    .await;
}

/// Read WS messages until one matches the predicate (with a timeout).
async fn recv_matching<S>(ws: &mut S, pred: impl Fn(&Value) -> bool) -> Value
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    let deadline = tokio::time::sleep(Duration::from_secs(8));
    tokio::pin!(deadline);
    let mut seen = Vec::new();
    loop {
        tokio::select! {
            _ = &mut deadline => panic!("timed out waiting for matching WS message; last seen: {seen:?}"),
            msg = ws.next() => {
                match msg {
                    Some(Ok(Message::Text(t))) => {
                        if let Ok(v) = serde_json::from_str::<Value>(&t) {
                            seen.push(v.clone());
                            if seen.len() > 12 { seen.remove(0); }
                            if pred(&v) {
                                return v;
                            }
                        }
                    }
                    Some(Ok(_)) => continue,
                    other => panic!("WS closed/error: {other:?}"),
                }
            }
        }
    }
}
