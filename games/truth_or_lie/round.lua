-- «Правда или Ложь» (Truth or Lie) — гибрид живой игры и скрипта.
-- Механика: играется вживую. Скрипт крутит очередь рассказчиков на TV,
-- ведущему даёт пульт для быстрого начисления баллов, а игрокам —
-- кнопки голосования «Правда» / «Ложь» (опционально).
--
-- Фазы: story (рассказчик рассказывает) -> vote (игроки голосуют) -> award.
--   story: TV показывает имя рассказчика; ведущий жмёт «Голосование» или
--          сразу начисляет баллы вручную.
--   vote:  игроки (кроме рассказчика) жмут «Правда»/«Ложь»; ведущий
--          открывает правду — угадавшие получают очки.
--   award: ведущий может доначислить баллы вручную и перейти к следующему.
--
-- config: scoring.per_guess, voting (bool). Таймеров нет: ведущий управляет темпом.

local cfg = config or {}
local scoring = cfg.scoring or {}
local PER_GUESS = scoring.per_guess or 50
local VOTING = cfg.voting ~= false

local phase = "story"
local queue = {}        -- список player_id в порядке рассказов
local story_idx = 0
local votes = {}        -- voter_id -> "truth" | "lie"
local truth = nil       -- что открыл ведущий
local storyteller_confirmed = false

local function host_buttons(buttons)
    render_host({ type = "button_grid", buttons = buttons })
end

local function player_name(id)
    for _, p in ipairs(players) do
        if p.id == id then return p.name end
    end
    return id
end

local function storyteller()
    return queue[story_idx]
end

-- Пульт начисления: +/- каждому игроку (быстрая ручная модерация).
local function award_buttons(extra)
    local buttons = {}
    for _, b in ipairs(extra or {}) do buttons[#buttons + 1] = b end
    if story_idx < #queue then
        buttons[#buttons + 1] = { id = "next", label = "Следующий рассказчик" }
    else
        buttons[#buttons + 1] = { id = "next", label = "К итогам раунда" }
    end

    for _, p in ipairs(players) do
        buttons[#buttons + 1] = { id = "plus:" .. p.id, label = p.name .. " +" .. PER_GUESS }
        buttons[#buttons + 1] = { id = "minus:" .. p.id, label = p.name .. " −" .. PER_GUESS }
    end
    host_buttons(buttons)
end

local function show_story()
    phase = "story"
    votes = {}
    truth = nil
    storyteller_confirmed = false
    local owner = storyteller()
    play_sound("story")
    render_screen({
        type = "text_display",
        title = "Рассказывает: " .. player_name(owner),
        text = "История " .. story_idx .. " из " .. #queue .. ". Правда или ложь?",
    })
    render_player("*", { type = "text_display", title = "Слушаем!", text = "Рассказывает " .. player_name(owner) })
    render_player(owner, { type = "text_display", title = "Ваш выход!", text = "Расскажите свою историю" })
    render_player(owner, { type = "button_grid", title = "Что это было?", buttons = {
        { id = "story_truth", label = "Я рассказал правду" },
        { id = "story_lie", label = "Я рассказал ложь" },
    } })
    local extra = {}
    if VOTING then
        extra[#extra + 1] = { id = "result", label = "Результат" }
    end
    award_buttons(extra)
end

local function start_vote()
    phase = "vote"
    votes = {}
    local owner = storyteller()
    render_screen({ type = "text_display", title = "Голосование", text = "Выберите свой вариант на телефоне." })
    host_buttons({ { id = "result", label = "Показать результат" } })
    for _, p in ipairs(players) do
        if p.id ~= owner then
            render_player(p.id, { type = "button_grid", buttons = {
                { id = "truth", label = "Правда" },
                { id = "lie", label = "Ложь" },
            } })
        end

    end
end

local function reveal(kind)
    if phase ~= "vote" then return end
    phase = "award"
    truth = kind
    play_sound(kind == "truth" and "reveal" or "fail")
    local label = kind == "truth" and "ПРАВДА!" or "ЛОЖЬ!"
    local correct = 0
    for pid, v in pairs(votes) do
        if v == kind then
            add_score(pid, PER_GUESS)
            correct = correct + 1
        end

    end
    render_screen({ type = "text_display", title = label, text = "Угадали: " .. correct .. " из " .. (function()
        local n = 0
        for _ in pairs(votes) do n = n + 1 end
        return n
    end)() })
    render_player("*", { type = "text_display", title = label, text = "Смотрите итоги на экране" })
    award_buttons({})
end

local function reveal_storyteller_result()
    if phase ~= "vote" or not storyteller_confirmed then return end
    phase = "award"
    local expected = truth == "правду" and "truth" or "lie"
    local correct, total = 0, 0
    for pid, vote in pairs(votes) do
        total = total + 1
        if vote == expected then
            add_score(pid, PER_GUESS)
            correct = correct + 1
        end
    end
    play_sound(expected == "truth" and "reveal" or "fail")
    local label = expected == "truth" and "ПРАВДА!" or "ЛОЖЬ!"
    render_screen({ type = "text_display", title = "Рассказчик говорит: " .. truth, text = label .. " Угадали: " .. correct .. " из " .. total .. "." })
    render_player("*", { type = "text_display", title = label, text = "Смотрите итоги на экране." })
    award_buttons({})
end

function on_start()
    queue = {}
    for _, p in ipairs(players) do queue[#queue + 1] = p.id end
    -- Перемешиваем очередь рассказчиков.
    for i = #queue, 2, -1 do
        local j = math.random(i)
        queue[i], queue[j] = queue[j], queue[i]
    end
    story_idx = 0
    if #queue == 0 then
        finish_round()
        return
    end
    story_idx = 1
    show_story()
end

function on_player_action(player_id, payload)
    if phase == "story" and player_id == storyteller() and
        (payload.choice == "story_truth" or payload.choice == "story_lie" or payload.choice == "truth" or payload.choice == "lie") then
        storyteller_confirmed = true
        truth = (payload.choice == "story_truth" or payload.choice == "truth") and "правду" or "ложь"
    elseif phase == "vote" and player_id == storyteller() and
        (payload.choice == "story_truth" or payload.choice == "story_lie" or payload.choice == "truth" or payload.choice == "lie") then
        storyteller_confirmed = true
        truth = (payload.choice == "story_truth" or payload.choice == "truth") and "правду" or "ложь"
    elseif phase == "vote" and (payload.choice == "truth" or payload.choice == "lie") and player_id ~= storyteller() then
        if not votes[player_id] then votes[player_id] = payload.choice end
        render_player(player_id, { type = "text_display", title = "Голос принят!", text = "Ждём разоблачения…" })
    end
end

function on_host_action(action, payload)
    if (action == "result" or action == "vote") and phase == "story" then
        start_vote()
    elseif action == "result" and phase == "vote" and storyteller_confirmed then
        reveal_storyteller_result()
    elseif (action == "truth" or action == "lie") and phase == "vote" then
        reveal(action)
    elseif action:sub(1, 5) == "plus:" then
        add_score(action:sub(6), PER_GUESS)
    elseif action:sub(1, 6) == "minus:" then
        add_score(action:sub(7), -PER_GUESS)
    elseif action == "next" and (phase == "story" or phase == "award") then
        if phase == "story" then return end
        if story_idx < #queue then
            story_idx = story_idx + 1
            show_story()
        else
            render_screen({ type = "text_display", title = "Раунд окончен", text = "Все истории рассказаны!" })
            host_buttons({ { id = "finish", label = "Завершить раунд" } })
            phase = "done"
        end
    elseif action == "finish" and phase == "done" then
        finish_round()
    end
end

