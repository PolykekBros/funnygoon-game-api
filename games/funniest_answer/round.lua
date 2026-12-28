-- «Самый смешной ответ» (Funniest Answer) — reference round module.
-- The core knows nothing about the rules; everything lives here.
--
-- Host API available to scripts (wired in roadmap Stage 2):
--   render_screen(view)          -- big TV screen
--   render_host(view)            -- host remote
--   render_player(id, view)      -- one player's phone ("*" = all players)
--   add_score(id, points)
--   start_timer(seconds)
--   finish_round()
--
-- Hooks called by the core:
--   on_start(), on_player_action(id, payload),
--   on_host_action(action, payload), on_timer_end()

local phase = "input"
local answers = {}   -- player_id -> text
local votes = {}     -- voter_id -> answer_owner_id

function on_start()
    phase = "input"
    render_screen({ type = "text_display", title = "Самый смешной ответ", text = "Придумайте самый смешной ответ!" })
    render_host({ type = "button_grid", buttons = { { id = "show", label = "Показать ответы" } } })
    render_player("*", { type = "text_input", prompt = "Ваш ответ:", max_length = 120 })
    start_timer(60)
end

function on_player_action(player_id, payload)
    if phase == "input" and payload.text then
        answers[player_id] = payload.text
    elseif phase == "vote" and payload.choice then
        if payload.choice ~= player_id then
            votes[player_id] = payload.choice
        end
    end
end

function on_host_action(action, payload)
    if action == "show" then
        phase = "vote"
        local options = {}
        for owner, text in pairs(answers) do
            options[#options + 1] = { id = owner, label = text }
        end
        render_screen({ type = "text_display", title = "Голосование", text = "Выберите самый смешной ответ" })
        render_player("*", { type = "button_grid", buttons = options })
        start_timer(30)
    end
end

function on_timer_end()
    if phase == "vote" then
        local tally = {}
        for _, owner in pairs(votes) do
            tally[owner] = (tally[owner] or 0) + 1
        end
        for owner, count in pairs(tally) do
            add_score(owner, count * 100)
        end
        finish_round()
    end
end