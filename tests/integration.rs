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
    let token = new_host("integration").await;
    let slug = format!("it-{}", uuid::Uuid::new_v4());
    let game = post(
        "/api/games",
        json!({ "slug": slug, "title": "IT", "rounds": [{ "module": "ping_pong" }] }),
        Some(&token),
    )
    .await;
    let gid = game["id"].as_str().unwrap();
    let session = post("/api/sessions", json!({ "game_id": gid }), Some(&token)).await;
    let code = session["room_code"].as_str().unwrap().to_string();
    let player = post(
        &format!("/api/sessions/{code}/join"),
        json!({ "name": "Тест", "emoji": "🤖" }),
        None,
    )
    .await;
    let pid = player["player"]["id"].as_str().unwrap().to_string();
    let ptoken = player["reconnect_token"].as_str().unwrap().to_string();
    (token, code, pid, ptoken)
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

/// Read WS messages until one matches the predicate (with a timeout).
async fn recv_matching<S>(ws: &mut S, pred: impl Fn(&Value) -> bool) -> Value
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    let deadline = tokio::time::sleep(Duration::from_secs(8));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => panic!("timed out waiting for matching WS message"),
            msg = ws.next() => {
                match msg {
                    Some(Ok(Message::Text(t))) => {
                        if let Ok(v) = serde_json::from_str::<Value>(&t)
                            && pred(&v)
                        {
                            return v;
                        }
                    }
                    Some(Ok(_)) => continue,
                    other => panic!("WS closed/error: {other:?}"),
                }
            }
        }
    }
}
