-- «Угадай, что ответил(а)» (Guess the Answer).
-- Фазы: input -> guess.
--   input: каждому игроку раздаётся УНИКАЛЬНЫЙ вопрос из пула (TextInput).
--          У каждого вопроса ведущий заранее задал 3 варианта ответа.
--   guess: TV по очереди показывает [Имя] + [Вопрос]; всем, кроме автора,
--          на телефоны приходит button_grid из 4 вариантов (3 ведущих +
--          реальный ответ игрока). Угадавшие получают очки автоматически;
--          ведущий может доначислить вручную.
--
-- config: questions = { {text, options = {"…","…","…"}}, … } (обязательны
--         3 варианта на вопрос), scoring.per_award.
-- Таймеров нет: все переходы делает ведущий кнопками.

local cfg = config or {}
local scoring = cfg.scoring or {}
local PER_AWARD = scoring.per_award or 100

local phase = "input"
local assignment = {}   -- player_id -> question text
local qoptions = {}     -- player_id -> { три варианта ведущего }
local answers = {}      -- player_id -> answer text
local order = {}        -- порядок показа: список player_id (кто ответил)
local show_idx = 0
local revealed = false
local votes = {}        -- voter_id -> выбранный label
local show_options = {} -- текущая карточка: индекс варианта -> label
local awarded = {}      -- [show_idx] -> { player_id = true }
local notified_all_answers = false

local function host_buttons(buttons)
    render_host({ type = "button_grid", buttons = buttons })
end

local function player_name(id)
    for _, p in ipairs(players) do
        if p.id == id then return p.name end
    end
    return id
end

-- Кнопки ведущего для текущей карточки: раскрыть + доначислить + дальше.
local function award_buttons()
    local buttons = {}
    if not revealed then
        buttons[#buttons + 1] = { id = "reveal", label = "Открыть ответ" }
    else
        buttons[#buttons + 1] = { id = "next", label = "Следующий игрок" }
    end
    for _, p in ipairs(players) do
        local owner = order[show_idx]
        if p.id ~= owner then
            local mark = (awarded[show_idx] and awarded[show_idx][p.id]) and " ✓" or ""
            buttons[#buttons + 1] = { id = "award:" .. p.id, label = p.name .. mark }
        end
    end
    host_buttons(buttons)
end

-- Перемешать копию списка (Фишер–Йетс).
local function shuffled(list)
    local t = {}
    for i, v in ipairs(list) do t[i] = v end
    for i = #t, 2, -1 do
        local j = math.random(i)
        t[i], t[j] = t[j], t[i]
    end
    return t
end

local function show_current()
    revealed = false
    votes = {}
    local owner = order[show_idx]
    render_screen({
        type = "text_display",
        title = player_name(owner),
        text = assignment[owner] or "—",
    })
    -- Варианты: 3 от ведущего + реальный ответ, порядок перемешан.
    local labels = {}
    local answer = answers[owner]
    local normalized_answer = answer:match("^%s*(.-)%s*$"):lower()
    for _, option in ipairs(qoptions[owner] or {}) do
        local normalized_option = option:match("^%s*(.-)%s*$"):lower()
        if normalized_option ~= normalized_answer then
            labels[#labels + 1] = option
        end
    end
    labels[#labels + 1] = answer
    labels = shuffled(labels)
    local buttons = {}
    for i, label in ipairs(labels) do
        buttons[#buttons + 1] = { id = "opt:" .. i, label = label }
    end
    for _, p in ipairs(players) do
        if p.id == owner then
            render_player(p.id, { type = "text_display", title = "Ваш вопрос на экране!", text = "Остальные угадывают, что вы ответили" })
        else
            render_player(p.id, {
                type = "button_grid",
                title = "Что ответил(а) " .. player_name(owner) .. "?\n" .. assignment[owner],
                buttons = buttons,
            })
        end
    end
    -- Индексы -> текст варианта (для проверки голосов).
    show_options = labels
    award_buttons()
end

function on_start()
    phase = "input"
    assignment = {}
    qoptions = {}
    answers = {}
    order = {}
    show_idx = 0
    awarded = {}
    notified_all_answers = false

    -- Берём только вопросы с тремя вариантами от ведущего; пул перемешивается.
    local pool = {}
    for _, q in ipairs(questions or {}) do
        if q.text and q.options and #q.options >= 3 then
            pool[#pool + 1] = q
        end
    end
    pool = shuffled(pool)
    if #pool == 0 then
        render_screen({ type = "text_display", title = "Угадай, что ответил(а)", text = "Нет вопросов с вариантами ответа — добавьте их в настройках игры." })
        host_buttons({ { id = "finish", label = "Завершить раунд" } })
        phase = "done"
        return
    end

    render_screen({ type = "text_display", title = "Угадай, что ответил(а)", text = "Отвечайте на свои вопросы на телефонах!" })
    host_buttons({ { id = "show", label = "Начать показ" } })
    for i, p in ipairs(players) do
        local q = pool[((i - 1) % #pool) + 1]
        assignment[p.id] = q.text
        qoptions[p.id] = { q.options[1], q.options[2], q.options[3] }
        render_player(p.id, { type = "text_input", prompt = q.text, max_length = 120 })
    end
end

function on_player_action(player_id, payload)
    if phase == "input" and payload.text and payload.text ~= "" then
        if answers[player_id] == nil then
            order[#order + 1] = player_id
        end
        answers[player_id] = payload.text
        render_player(player_id, { type = "text_display", title = "Ответ принят!", text = "Ждём остальных…" })
        local received = #order
        local total = #players
        render_host({ type = "button_grid", title = "Ответов: " .. received .. " из " .. total, buttons = {
            { id = "show", label = "Начать показ" },
        } })
        if received == total and not notified_all_answers then
            notified_all_answers = true
            render_host({ type = "text_display", title = "Все ответы получены", text = "Можно начинать показ." })
        end
    elseif phase == "guess" and not revealed and payload.choice then
        local owner = order[show_idx]
        if player_id == owner or votes[player_id] then return end
        local idx = tonumber(tostring(payload.choice):match("^opt:(%d+)$"))
        if idx and show_options and show_options[idx] then
            votes[player_id] = show_options[idx]
            render_player(player_id, { type = "text_display", title = "Выбор принят!", text = "Ждём, что откроет ведущий…" })
        end
    end
end

local function reveal()
    revealed = true
    local owner = order[show_idx]
    local correct = 0
    awarded[show_idx] = awarded[show_idx] or {}
    for pid, label in pairs(votes) do
        if label == answers[owner] and not awarded[show_idx][pid] then
            awarded[show_idx][pid] = true
            add_score(pid, PER_AWARD)
            correct = correct + 1
            render_player(pid, { type = "text_display", title = "Верно! +" .. PER_AWARD, text = player_name(owner) .. " ответил(а): " .. answers[owner] })
        else
            render_player(pid, { type = "text_display", title = "Мимо!", text = player_name(owner) .. " ответил(а): " .. answers[owner] })
        end
    end
    play_sound(correct > 0 and "win" or "reveal")
    render_screen({
        type = "text_display",
        title = player_name(owner) .. " ответил(а):",
        text = answers[owner] .. "\nУгадали: " .. correct,
    })
    award_buttons()
end

local function begin_guess()
    if #order == 0 then
        render_screen({ type = "text_display", title = "Нет ответов", text = "Никто не ответил — раунд завершён." })
        finish_round()
        return
    end
    phase = "guess"
    show_idx = 1
    show_current()
end

function on_host_action(action, payload)
    if action == "show" and phase == "input" then
        begin_guess()
    elseif phase == "guess" then
        if action == "reveal" and not revealed then
            reveal()
        elseif action:sub(1, 6) == "award:" then
            local pid = action:sub(7)
            awarded[show_idx] = awarded[show_idx] or {}
            if not awarded[show_idx][pid] then
                awarded[show_idx][pid] = true
                add_score(pid, PER_AWARD)
                award_buttons()
            end
        elseif action == "next" and revealed then
            if show_idx < #order then
                show_idx = show_idx + 1
                show_current()
            else
                render_screen({ type = "text_display", title = "Раунд окончен", text = "Все ответы раскрыты!" })
                render_player("*", { type = "text_display", title = "Раунд окончен", text = "Смотрите итоги на экране!" })
                host_buttons({ { id = "finish", label = "Завершить раунд" } })
                phase = "done"
            end
        end
    elseif action == "finish" and phase == "done" then
        finish_round()
    end
end
