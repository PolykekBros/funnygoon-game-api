-- «Угадай, что ответил(а)» (Guess the Answer).
-- Фазы: input -> guess.
--   input: каждому игроку раздаётся УНИКАЛЬНЫЙ вопрос из пула (TextInput).
--   guess: TV по очереди показывает [Имя] + [Вопрос]; ведущий открывает
--          правильный ответ и кликает по игрокам, которым начислить баллы.
--
-- config: timers.input, scoring.per_award.

local cfg = config or {}
local timers = cfg.timers or {}
local scoring = cfg.scoring or {}
local INPUT_SECONDS = timers.input or 60
local PER_AWARD = scoring.per_award or 100

local phase = "input"
local assignment = {}   -- player_id -> question text
local answers = {}      -- player_id -> answer text
local order = {}        -- порядок показа: список player_id (кто ответил)
local show_idx = 0
local revealed = false
local awarded = {}      -- [show_idx] -> { player_id = true }

local function host_buttons(buttons)
    render_host({ type = "button_grid", buttons = buttons })
end

local function player_name(id)
    for _, p in ipairs(players) do
        if p.id == id then return p.name end
    end
    return id
end

-- Кнопки ведущего для текущей карточки: раскрыть + начислить каждому игроку.
local function award_buttons()
    local buttons = {}
    if not revealed then
        buttons[#buttons + 1] = { id = "reveal", label = "Открыть ответ" }
    end
    for _, p in ipairs(players) do
        local owner = order[show_idx]
        if p.id ~= owner then
            local mark = (awarded[show_idx] and awarded[show_idx][p.id]) and " ✓" or ""
            buttons[#buttons + 1] = { id = "award:" .. p.id, label = p.name .. mark }
        end
    end
    buttons[#buttons + 1] = { id = "next", label = "Следующий игрок" }
    host_buttons(buttons)
end

local function show_current()
    revealed = false
    local owner = order[show_idx]
    render_screen({
        type = "text_display",
        title = player_name(owner),
        text = assignment[owner] or "—",
    })
    award_buttons()
end

function on_start()
    phase = "input"
    assignment = {}
    answers = {}
    order = {}
    show_idx = 0
    awarded = {}

    -- Раздаём уникальные вопросы (пул перемешивается).
    local pool = {}
    for _, q in ipairs(questions or {}) do pool[#pool + 1] = q.text end
    for i = #pool, 2, -1 do
        local j = math.random(i)
        pool[i], pool[j] = pool[j], pool[i]
    end
    if #pool == 0 then pool[1] = "Расскажите что-нибудь интересное о себе" end

    render_screen({ type = "text_display", title = "Угадай, что ответил(а)", text = "Отвечайте на свои вопросы на телефонах!" })
    host_buttons({ { id = "show", label = "Начать показ" } })
    for i, p in ipairs(players) do
        local q = pool[((i - 1) % #pool) + 1]
        assignment[p.id] = q
        render_player(p.id, { type = "text_input", prompt = q, max_length = 120 })
    end
    start_timer(INPUT_SECONDS)
end

function on_player_action(player_id, payload)
    if phase == "input" and payload.text and payload.text ~= "" then
        if answers[player_id] == nil then
            order[#order + 1] = player_id
        end
        answers[player_id] = payload.text
        render_player(player_id, { type = "text_display", title = "Ответ принят!", text = "Ждём остальных…" })
    end
end

local function begin_guess()
    if #order == 0 then
        render_screen({ type = "text_display", title = "Нет ответов", text = "Никто не ответил — раунд завершён." })
        finish_round()
        return
    end
    phase = "guess"
    show_idx = 1
    render_player("*", { type = "text_display", title = "Угадываем!", text = "Смотрите на экран и угадывайте вслух" })
    show_current()
end

function on_host_action(action, payload)
    if action == "show" and phase == "input" then
        begin_guess()
    elseif phase == "guess" then
        local owner = order[show_idx]
        if action == "reveal" and not revealed then
            revealed = true
            render_screen({
                type = "text_display",
                title = player_name(owner) .. " ответил(а):",
                text = answers[owner],
            })
            award_buttons()
        elseif action:sub(1, 6) == "award:" then
            local pid = action:sub(7)
            awarded[show_idx] = awarded[show_idx] or {}
            if not awarded[show_idx][pid] then
                awarded[show_idx][pid] = true
                add_score(pid, PER_AWARD)
                award_buttons()
            end
        elseif action == "next" then
            if show_idx < #order then
                show_idx = show_idx + 1
                show_current()
            else
                render_screen({ type = "text_display", title = "Раунд окончен", text = "Все ответы раскрыты!" })
                host_buttons({ { id = "finish", label = "Завершить раунд" } })
                phase = "done"
            end
        end
    elseif action == "finish" and phase == "done" then
        finish_round()
    end
end

function on_timer_end()
    if phase == "input" then
        begin_guess()
    end
end
