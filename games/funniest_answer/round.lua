-- «Самый смешной ответ» (Funniest Answer).
-- Фазы: input -> reveal -> vote -> results.
--   input:   TV показывает вопрос, игроки вводят ответы (TextInput).
--   reveal:  ведущий кнопкой «Следующий ответ» по очереди открывает карточки.
--   vote:    игроки голосуют за чужой ответ (ButtonGrid без своего).
--   results: голоса подсчитаны, очки начислены, ведущий завершает раунд.
--
-- config (из плейлиста игры): question, timers.input / timers.vote, scoring.per_vote.

local cfg = config or {}
local timers = cfg.timers or {}
local scoring = cfg.scoring or {}
local INPUT_SECONDS = timers.input or 60
local VOTE_SECONDS = timers.vote or 30
local PER_VOTE = scoring.per_vote or 100

local phase = "input"
local answers = {}      -- player_id -> text
local order = {}        -- порядок раскрытия: список player_id
local reveal_idx = 0
local votes = {}        -- voter_id -> answer_owner_id

local function question_text()
    if cfg.question then return cfg.question end
    if questions and #questions > 0 then
        return questions[math.random(#questions)].text
    end
    return "Придумайте самый смешной ответ!"
end

local function host_buttons(buttons)
    render_host({ type = "button_grid", buttons = buttons })
end

local function player_name(id)
    for _, p in ipairs(players) do
        if p.id == id then return p.name end
    end
    return id
end

local function begin_reveal()
    phase = "reveal"
    reveal_idx = 0
    render_player("*", { type = "text_display", title = "Смотрим ответы", text = "Ведущий показывает ответы на экране" })
    host_buttons({ { id = "next", label = "Следующий ответ" } })
    render_screen({ type = "text_display", title = "Раскрытие ответов", text = "Ведущий, жмите «Следующий ответ»" })
end

local function start_vote()
    phase = "vote"
    votes = {}
    render_screen({ type = "text_display", title = "Голосование", text = "Выберите самый смешной ответ (за свой голосовать нельзя)" })
    host_buttons({ { id = "end_vote", label = "Завершить голосование" } })
    -- Каждому игроку — список чужих ответов.
    for _, p in ipairs(players) do
        local options = {}
        for _, owner in ipairs(order) do
            if owner ~= p.id then
                options[#options + 1] = { id = owner, label = answers[owner] }
            end
        end
        render_player(p.id, { type = "button_grid", buttons = options })
    end
    start_timer(VOTE_SECONDS)
end

local function tally()
    phase = "results"
    local counts = {}
    for _, owner in pairs(votes) do
        counts[owner] = (counts[owner] or 0) + 1
    end
    local lines = {}
    for _, owner in ipairs(order) do
        local n = counts[owner] or 0
        if n > 0 then add_score(owner, n * PER_VOTE) end
        lines[#lines + 1] = player_name(owner) .. ": " .. answers[owner] .. " — " .. n .. " гол."
    end
    render_screen({ type = "text_display", title = "Итоги голосования", text = table.concat(lines, "\n") })
    render_player("*", { type = "text_display", title = "Раунд окончен", text = "Смотрите итоги на экране!" })
    host_buttons({ { id = "finish", label = "Завершить раунд" } })
end

function on_start()
    phase = "input"
    answers = {}
    order = {}
    reveal_idx = 0
    votes = {}
    render_screen({ type = "text_display", title = "Самый смешной ответ", text = question_text() })
    host_buttons({ { id = "show", label = "Показать ответы" } })
    render_player("*", { type = "text_input", prompt = "Ваш ответ:", max_length = 120 })
    start_timer(INPUT_SECONDS)
end

function on_player_action(player_id, payload)
    if phase == "input" and payload.text and payload.text ~= "" then
        if answers[player_id] == nil then
            order[#order + 1] = player_id
        end
        answers[player_id] = payload.text
        render_player(player_id, { type = "text_display", title = "Ответ принят!", text = payload.text })
        render_screen({ type = "text_display", title = "Самый смешной ответ", text = "Ответов: " .. #order })
    elseif phase == "vote" and payload.choice then
        -- Нельзя голосовать за себя или за несуществующий ответ.
        if payload.choice ~= player_id and answers[payload.choice] then
            votes[player_id] = payload.choice
            render_player(player_id, { type = "text_display", title = "Голос принят!", text = "Ждём остальных…" })
        end
    end
end

function on_host_action(action, payload)
    if action == "show" and phase == "input" then
        if #order == 0 then
            render_screen({ type = "text_display", title = "Нет ответов", text = "Никто не ответил — раунд завершён." })
            finish_round()
            return
        end
        begin_reveal()
    elseif action == "next" and phase == "reveal" then
        if reveal_idx < #order then
            reveal_idx = reveal_idx + 1
            local owner = order[reveal_idx]
            render_screen({ type = "text_display", title = player_name(owner), text = answers[owner] })
            if reveal_idx == #order then
                host_buttons({ { id = "vote", label = "Начать голосование" } })
            end
        end
    elseif action == "vote" and phase == "reveal" then
        start_vote()
    elseif action == "end_vote" and phase == "vote" then
        tally()
    elseif action == "finish" and phase == "results" then
        finish_round()
    end
end

function on_timer_end()
    if phase == "input" then
        -- Время вышло: сразу к раскрытию (или завершение, если ответов нет).
        if #order == 0 then
            finish_round()
        else
            begin_reveal()
        end
    elseif phase == "vote" then
        tally()
    end
end
