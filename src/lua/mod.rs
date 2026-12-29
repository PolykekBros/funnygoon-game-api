use mlua::{Lua, Result as LuaResult, Table, Value};

#[cfg(test)]
mod rounds_tests;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// A sandboxed Lua round instance. The core knows nothing about game rules;
/// each round is a script exposing `on_start`, `on_player_action`,
/// `on_host_action`, `on_timer_end` and calling back into the host API
/// (`render_screen`, `render_player`, `render_host`, `add_score`, `start_timer`,
/// `finish_round`). Callbacks push commands onto a queue that the room runtime
/// drains and broadcasts.
pub struct RoundEngine {
    lua: Lua,
    commands: Arc<Mutex<Vec<LuaCommand>>>,
}

/// Commands a Lua script emits back to the core.
#[derive(Debug, Clone)]
pub enum LuaCommand {
    RenderScreen(serde_json::Value),
    RenderHost(serde_json::Value),
    /// `player_id == "*"` broadcasts to every player.
    RenderPlayer {
        player_id: String,
        view: serde_json::Value,
    },
    AddScore {
        player_id: String,
        points: i32,
    },
    StartTimer {
        seconds: u32,
    },
    /// Client-side sound effect trigger, e.g. `play_sound("tick")`.
    PlaySound {
        name: String,
    },
    FinishRound,
}

impl RoundEngine {
    /// Load a round script from `games/<module>/round.lua`.
    ///
    /// `players` is the current roster `[{id, name, emoji, score}]` exposed to
    /// Lua as a global `players` table; `config` is the round's config table.
    pub fn load(
        module_dir: &Path,
        players: &[serde_json::Value],
        config: &serde_json::Value,
    ) -> LuaResult<Self> {
        let lua = Lua::new();
        let commands: Arc<Mutex<Vec<LuaCommand>>> = Arc::new(Mutex::new(Vec::new()));

        // Sandbox: remove dangerous standard libraries before loading untrusted scripts.
        let globals = lua.globals();
        for lib in ["os", "io", "package", "debug", "dofile", "loadfile"] {
            globals.set(lib, Value::Nil)?;
        }

        Self::register_api(&lua, &commands)?;

        // Inject roster + config globals.
        let players_tbl = lua.create_table()?;
        for (i, p) in players.iter().enumerate() {
            players_tbl.set(i + 1, json_to_lua(&lua, p)?)?;
        }
        globals.set("players", players_tbl)?;
        globals.set("config", json_to_lua(&lua, config)?)?;

        // Question pack: a non-empty `config.questions` array from the game
        // playlist wins; otherwise fall back to games/<module>/questions.json.
        let custom = config.get("questions").and_then(|q| q.as_array());
        let pack = match custom {
            Some(arr) if !arr.is_empty() => serde_json::Value::Array(arr.clone()),
            _ => {
                let pack_path = module_dir.join("questions.json");
                if pack_path.exists() {
                    let raw = std::fs::read_to_string(&pack_path).map_err(mlua::Error::external)?;
                    serde_json::from_str::<serde_json::Value>(&raw)
                        .map_err(mlua::Error::external)?
                } else {
                    serde_json::json!([])
                }
            }
        };
        globals.set("questions", json_to_lua(&lua, &pack)?)?;

        let script =
            std::fs::read_to_string(module_dir.join("round.lua")).map_err(mlua::Error::external)?;
        lua.load(&script).set_name("round.lua").exec()?;
        Ok(Self { lua, commands })
    }

    fn register_api(lua: &Lua, commands: &Arc<Mutex<Vec<LuaCommand>>>) -> LuaResult<()> {
        let globals = lua.globals();

        {
            let q = commands.clone();
            globals.set(
                "render_screen",
                lua.create_function(move |_, view: Value| {
                    q.lock()
                        .unwrap()
                        .push(LuaCommand::RenderScreen(lua_to_json(view)?));
                    Ok(())
                })?,
            )?;
        }
        {
            let q = commands.clone();
            globals.set(
                "render_host",
                lua.create_function(move |_, view: Value| {
                    q.lock()
                        .unwrap()
                        .push(LuaCommand::RenderHost(lua_to_json(view)?));
                    Ok(())
                })?,
            )?;
        }
        {
            let q = commands.clone();
            globals.set(
                "render_player",
                lua.create_function(move |_, (pid, view): (String, Value)| {
                    q.lock().unwrap().push(LuaCommand::RenderPlayer {
                        player_id: pid,
                        view: lua_to_json(view)?,
                    });
                    Ok(())
                })?,
            )?;
        }
        {
            let q = commands.clone();
            globals.set(
                "add_score",
                lua.create_function(move |_, (pid, points): (String, i32)| {
                    q.lock().unwrap().push(LuaCommand::AddScore {
                        player_id: pid,
                        points,
                    });
                    Ok(())
                })?,
            )?;
        }
        {
            let q = commands.clone();
            globals.set(
                "start_timer",
                lua.create_function(move |_, seconds: u32| {
                    q.lock().unwrap().push(LuaCommand::StartTimer { seconds });
                    Ok(())
                })?,
            )?;
        }
        {
            let q = commands.clone();
            globals.set(
                "play_sound",
                lua.create_function(move |_, name: String| {
                    q.lock().unwrap().push(LuaCommand::PlaySound { name });
                    Ok(())
                })?,
            )?;
        }
        {
            let q = commands.clone();
            globals.set(
                "finish_round",
                lua.create_function(move |_, ()| {
                    q.lock().unwrap().push(LuaCommand::FinishRound);
                    Ok(())
                })?,
            )?;
        }
        Ok(())
    }

    pub fn on_start(&self) -> LuaResult<()> {
        self.call_hook("on_start", ())
    }

    pub fn on_player_action(&self, player_id: &str, payload: serde_json::Value) -> LuaResult<()> {
        let payload = json_to_lua(&self.lua, &payload)?;
        self.call_hook("on_player_action", (player_id, payload))
    }

    pub fn on_host_action(&self, action: &str, payload: serde_json::Value) -> LuaResult<()> {
        let payload = json_to_lua(&self.lua, &payload)?;
        self.call_hook("on_host_action", (action, payload))
    }

    pub fn on_timer_end(&self) -> LuaResult<()> {
        self.call_hook("on_timer_end", ())
    }

    /// Drain all commands emitted since the last drain.
    pub fn drain_commands(&self) -> Vec<LuaCommand> {
        std::mem::take(&mut *self.commands.lock().unwrap())
    }

    fn call_hook<A: mlua::IntoLuaMulti>(&self, name: &str, args: A) -> LuaResult<()> {
        let globals = self.lua.globals();
        if let Ok(func) = globals.get::<mlua::Function>(name) {
            func.call::<()>(args)?;
        }
        Ok(())
    }
}

/// Convert a JSON value into a Lua value (tables for objects/arrays).
pub fn json_to_lua(lua: &Lua, value: &serde_json::Value) -> LuaResult<Value> {
    Ok(match value {
        serde_json::Value::Null => Value::Nil,
        serde_json::Value::Bool(b) => Value::Boolean(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Integer(i)
            } else {
                Value::Number(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => Value::String(lua.create_string(s)?),
        serde_json::Value::Array(arr) => {
            let t = lua.create_table()?;
            for (i, v) in arr.iter().enumerate() {
                t.set(i + 1, json_to_lua(lua, v)?)?;
            }
            Value::Table(t)
        }
        serde_json::Value::Object(obj) => {
            let t = lua.create_table()?;
            for (k, v) in obj {
                t.set(k.as_str(), json_to_lua(lua, v)?)?;
            }
            Value::Table(t)
        }
    })
}

/// Convert a Lua value back into JSON (for render commands).
pub fn lua_to_json(value: Value) -> LuaResult<serde_json::Value> {
    Ok(match value {
        Value::Nil => serde_json::Value::Null,
        Value::Boolean(b) => serde_json::Value::Bool(b),
        Value::Integer(i) => serde_json::json!(i),
        Value::Number(n) => serde_json::json!(n),
        Value::String(s) => serde_json::Value::String(s.to_str()?.to_string()),
        Value::Table(t) => table_to_json(t)?,
        other => serde_json::Value::String(format!("{:?}", other)),
    })
}

fn table_to_json(t: Table) -> LuaResult<serde_json::Value> {
    let len = t.raw_len();
    if len > 0 {
        let mut arr = Vec::with_capacity(len);
        for i in 1..=len {
            arr.push(lua_to_json(t.get::<Value>(i)?)?);
        }
        Ok(serde_json::Value::Array(arr))
    } else {
        let mut map = serde_json::Map::new();
        for pair in t.pairs::<String, Value>() {
            let (k, v) = pair?;
            map.insert(k, lua_to_json(v)?);
        }
        Ok(serde_json::Value::Object(map))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_round(dir: &Path, src: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("round.lua"), src).unwrap();
    }

    #[test]
    fn json_lua_roundtrip() {
        let lua = Lua::new();
        // Note: Lua tables cannot hold nil values, so JSON null is not round-trippable.
        let v = serde_json::json!({"a": 1, "b": [true, "x", 2.5], "c": {"d": "y"}});
        let back = lua_to_json(json_to_lua(&lua, &v).unwrap()).unwrap();
        assert_eq!(v, back);
    }

    #[test]
    fn commands_are_queued_and_drained() {
        let dir = std::env::temp_dir().join(format!("fg-test-{}", uuid::Uuid::new_v4()));
        write_round(
            &dir,
            r#"
            function on_start()
                render_screen({ type = "text_display", title = "hi" })
                add_score("p1", 100)
                start_timer(5)
                play_sound("tick")
            end
            function on_player_action(id, payload)
                render_player(id, { type = "text_display", text = payload.text })
            end
            function on_timer_end() finish_round() end
            "#,
        );
        let players = vec![serde_json::json!({"id": "p1", "name": "A", "emoji": "🙂"})];
        let engine = RoundEngine::load(&dir, &players, &serde_json::json!({})).unwrap();

        engine.on_start().unwrap();
        let cmds = engine.drain_commands();
        assert_eq!(cmds.len(), 4);
        assert!(matches!(cmds[0], LuaCommand::RenderScreen(_)));
        assert!(matches!(cmds[1], LuaCommand::AddScore { points: 100, .. }));
        assert!(matches!(cmds[2], LuaCommand::StartTimer { seconds: 5 }));
        assert!(matches!(&cmds[3], LuaCommand::PlaySound { name } if name == "tick"));
        assert!(engine.drain_commands().is_empty());

        engine
            .on_player_action("p1", serde_json::json!({"text": "hello"}))
            .unwrap();
        let cmds = engine.drain_commands();
        assert!(
            matches!(&cmds[0], LuaCommand::RenderPlayer { player_id, .. } if player_id == "p1")
        );

        engine.on_timer_end().unwrap();
        assert!(matches!(
            engine.drain_commands()[0],
            LuaCommand::FinishRound
        ));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn question_pack_is_injected() {
        let dir = std::env::temp_dir().join(format!("fg-pack-{}", uuid::Uuid::new_v4()));
        write_round(
            &dir,
            r#"
            function on_start()
                render_screen({ type = "text_display", title = questions[1].text, n = #questions })
            end
            "#,
        );
        std::fs::write(
            dir.join("questions.json"),
            r#"[{"text":"Первый?"},{"text":"Второй?"}]"#,
        )
        .unwrap();
        let engine = RoundEngine::load(&dir, &[], &serde_json::json!({})).unwrap();
        engine.on_start().unwrap();
        let cmds = engine.drain_commands();
        let LuaCommand::RenderScreen(view) = &cmds[0] else {
            panic!("expected render_screen");
        };
        assert_eq!(view["title"], "Первый?");
        assert_eq!(view["n"], 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn config_questions_override_pack_file() {
        let dir = std::env::temp_dir().join(format!("fg-cfgq-{}", uuid::Uuid::new_v4()));
        write_round(
            &dir,
            r#"
            function on_start()
                render_screen({ type = "text_display", title = questions[1].text, n = #questions })
            end
            "#,
        );
        std::fs::write(dir.join("questions.json"), r#"[{"text":"Файловый?"}]"#).unwrap();
        let config = serde_json::json!({"questions": [{"text": "Свой?"}, {"text": "Ещё?"}]});
        let engine = RoundEngine::load(&dir, &[], &config).unwrap();
        engine.on_start().unwrap();
        let LuaCommand::RenderScreen(view) = &engine.drain_commands()[0] else {
            panic!("expected render_screen");
        };
        assert_eq!(view["title"], "Свой?");
        assert_eq!(view["n"], 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn empty_config_questions_fall_back_to_pack_file() {
        let dir = std::env::temp_dir().join(format!("fg-cfgq-empty-{}", uuid::Uuid::new_v4()));
        write_round(
            &dir,
            r#"function on_start() render_screen({ type = "text_display", title = questions[1].text }) end"#,
        );
        std::fs::write(dir.join("questions.json"), r#"[{"text":"Файловый?"}]"#).unwrap();
        let engine = RoundEngine::load(&dir, &[], &serde_json::json!({"questions": []})).unwrap();
        engine.on_start().unwrap();
        let LuaCommand::RenderScreen(view) = &engine.drain_commands()[0] else {
            panic!("expected render_screen");
        };
        assert_eq!(view["title"], "Файловый?");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_pack_defaults_to_empty() {
        let dir = std::env::temp_dir().join(format!("fg-nopack-{}", uuid::Uuid::new_v4()));
        write_round(
            &dir,
            r#"function on_start() render_screen({ type = "text_display", n = #questions }) end"#,
        );
        let engine = RoundEngine::load(&dir, &[], &serde_json::json!({})).unwrap();
        engine.on_start().unwrap();
        let LuaCommand::RenderScreen(view) = &engine.drain_commands()[0] else {
            panic!("expected render_screen");
        };
        assert_eq!(view["n"], 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn sandbox_blocks_os() {
        let dir = std::env::temp_dir().join(format!("fg-sandbox-{}", uuid::Uuid::new_v4()));
        write_round(&dir, r#"function on_start() os.execute("echo pwned") end"#);
        let engine = RoundEngine::load(&dir, &[], &serde_json::json!({})).unwrap();
        // os is nil -> calling it errors rather than executing.
        assert!(engine.on_start().is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
