-- «Самый смешной ответ» (Funniest Answer).
-- Фазы: input -> reveal -> vote -> results.
--   input:   TV показывает вопрос, игроки вводят ответы (TextInput).
--   reveal:  ведущий открывает все ответы одновременно и анонимно.
--   vote:    игроки голосуют за чужой ответ (ButtonGrid без своего).
--   results: голоса подсчитаны, очки начислены, ведущий завершает раунд.
--
-- config (из плейлиста игры): question, scoring.per_vote.
-- Таймеров нет: все переходы делает ведущий кнопками.

local cfg = config or {}
local scoring = cfg.scoring or {}
local PER_VOTE = scoring.per_vote or 100

local phase = "input"
local answers = {}      -- player_id -> text
local order = {}        -- порядок раскрытия: список player_id
local votes = {}        -- voter_id -> answer_owner_id
local notified_all_answers = false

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

local function render_answers(title, counts)
    local lines = {}
    for i, owner in ipairs(order) do
        local suffix = counts and (" — " .. (counts[owner] or 0) .. " гол.") or ""
        lines[#lines + 1] = i .. ". " .. answers[owner] .. suffix
    end
    render_screen({ type = "text_display", title = title, text = table.concat(lines, "\n\n") })
end

local function begin_reveal()
    phase = "reveal"
    render_player("*", { type = "text_display", title = "Смотрим ответы", text = "Все ответы на большом экране" })
    render_host({ type = "button_grid", title = "Все ответы показаны", buttons = {
        { id = "vote", label = "Начать голосование" },
    } })
    render_answers("Ответы игроков")
end

local function start_vote()
    phase = "vote"
    votes = {}
    render_answers("Голосование: выберите самый смешной ответ")
    host_buttons({ { id = "end_vote", label = "Завершить голосование" } })
    -- Каждому игроку — список чужих ответов.
    for _, p in ipairs(players) do
        local options = {}
        for i, owner in ipairs(order) do
            if owner ~= p.id then
                options[#options + 1] = { id = owner, label = i .. ". " .. answers[owner] }
            end
        end
        if #options == 0 then
            render_player(p.id, { type = "text_display", title = "Нет вариантов для голосования", text = "За свой ответ голосовать нельзя." })
        else
            render_player(p.id, { type = "button_grid", title = "Выберите самый смешной ответ", buttons = options })
        end
    end
end

local function tally()
    phase = "results"
    local counts = {}
    for _, owner in pairs(votes) do
        counts[owner] = (counts[owner] or 0) + 1
    end
    for _, owner in ipairs(order) do
        local n = counts[owner] or 0
        if n > 0 then add_score(owner, n * PER_VOTE) end
    end
    render_answers("Итоги голосования", counts)
    render_player("*", { type = "text_display", title = "Раунд окончен", text = "Смотрите итоги на экране!" })
    host_buttons({ { id = "finish", label = "Завершить раунд" } })
end

function on_start()
    phase = "input"
    answers = {}
    order = {}
    votes = {}
    notified_all_answers = false
    render_screen({ type = "text_display", title = "Самый смешной ответ", text = question_text() })
    host_buttons({ { id = "show", label = "Показать ответы" } })
    render_player("*", { type = "text_input", prompt = "Ваш ответ:", max_length = 120 })
end

function on_player_action(player_id, payload)
    if phase == "input" and payload.text and payload.text ~= "" then
        if answers[player_id] == nil then
            order[#order + 1] = player_id
        end
        answers[player_id] = payload.text
        render_player(player_id, { type = "text_display", title = "Ответ принят!", text = payload.text })
        local total = #players
        local status = "Ответов: " .. #order .. " из " .. total
        if #order == total then status = "Все отправили свои ответы!" end
        render_screen({ type = "text_display", title = "Самый смешной ответ", text = status })
        render_host({ type = "button_grid", title = status, buttons = {
            { id = "show", label = "Показать ответы" },
        } })
        if #order == total and not notified_all_answers then
            notified_all_answers = true
            render_host({ type = "text_display", title = "Все ответы получены", text = "Можно показывать ответы." })
        end
    elseif phase == "vote" and payload.choice then
        -- Нельзя голосовать за себя или за несуществующий ответ.
        if not votes[player_id] and payload.choice ~= player_id and answers[payload.choice] then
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
    elseif action == "vote" and phase == "reveal" then
        start_vote()
    elseif action == "end_vote" and phase == "vote" then
        tally()
    elseif action == "finish" and phase == "results" then
        finish_round()
    end
end

