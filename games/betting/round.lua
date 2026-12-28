-- «Ставки / Лудомания» (Betting).
-- Фазы: choice -> stake -> results.
--   choice:  бинарный вопрос (ButtonGrid, например «Мандарины» / «Конфеты»).
--   stake:   BettingControl — сколько очков поставить + прогноз числа 0..N.
--   results: ведущий вводит реальное количество; ближайшие прогнозы среди
--            угадавших сторону делят банк проигравших (ничья — банк делится).
--
-- config: question, options = { {id, label}, {id, label} }, max_number,
--         timers.choice / timers.stake, min_stake.
--
-- Итоги (stake): ведущий жмёт «Победило: <сторона>» (host_action "side:<id>"),
-- получает TextInput и вводит реальное число (host_action "resolve",
-- payload = { text = "<число>" }). Прямой resolve с { number, side } тоже
-- поддерживается (тесты, старые клиенты).

local cfg = config or {}
local timers = cfg.timers or {}
local CHOICE_SECONDS = timers.choice or 30
local STAKE_SECONDS = timers.stake or 45
local MAX_NUMBER = cfg.max_number or 20
local MIN_STAKE = cfg.min_stake or 10

local question = cfg.question or "Что съедят быстрее: мандарины или конфеты?"
local options = cfg.options or {
    { id = "a", label = "Мандарины" },
    { id = "b", label = "Конфеты" },
}

local phase = "choice"
local choices = {}   -- player_id -> option id
local bets = {}      -- player_id -> { stake = n, guess = n }
local scores = {}    -- player_id -> текущий счёт (из ростера)
local pending_side = nil -- выбранная ведущим победившая сторона (ждём число)

local function host_buttons(buttons)
    render_host({ type = "button_grid", buttons = buttons })
end

local function player_name(id)
    for _, p in ipairs(players) do
        if p.id == id then return p.name end
    end
    return id
end

local function option_label(id)
    for _, o in ipairs(options) do
        if o.id == id then return o.label end
    end
    return id
end

local function begin_stake()
    phase = "stake"
    bets = {}
    render_screen({ type = "text_display", title = "Делайте ставки!", text = question })
    host_buttons({
        { id = "side:a", label = "Победило: " .. option_label("a") },
        { id = "side:b", label = "Победило: " .. option_label("b") },
    })
    for _, p in ipairs(players) do
        local bank = scores[p.id] or 0
        local max_stake = math.max(MIN_STAKE, bank)
        render_player(p.id, {
            type = "betting_control",
            min = MIN_STAKE,
            max = max_stake,
            bank = bank,
            max_number = MAX_NUMBER,
            prompt = "Ставка и прогноз числа (0.." .. MAX_NUMBER .. ")",
        })
    end
    start_timer(STAKE_SECONDS)
end

-- Ведущий вводит реальное число и правильную сторону: payload = { number, side }.
local function resolve(payload)
    phase = "results"
    local actual = tonumber(payload.number) or 0
    local side = payload.side

    -- Банк: суммы ставок всех, кто поставил (не больше их счёта).
    local bank = 0
    local eligible = {}   -- угадавшие сторону
    for pid, b in pairs(bets) do
        local stake = math.min(b.stake, math.max(scores[pid] or 0, MIN_STAKE))
        bank = bank + stake
        if side == nil or choices[pid] == side then
            eligible[#eligible + 1] = { pid = pid, guess = b.guess, stake = stake }
        end
    end

    local lines = {}
    if #eligible == 0 or bank == 0 then
        lines[1] = "Никто не угадал сторону — банк сгорает!"
        -- Проигравшие всё равно теряют ставки.
        for pid, b in pairs(bets) do
            local stake = math.min(b.stake, math.max(scores[pid] or 0, MIN_STAKE))
            add_score(pid, -stake)
        end
    else
        -- Ближайший прогноз (минимальная разница |guess - actual|).
        local best = nil
        for _, e in ipairs(eligible) do
            local d = math.abs(e.guess - actual)
            if best == nil or d < best then best = d end
        end
        local winners = {}
        for _, e in ipairs(eligible) do
            if math.abs(e.guess - actual) == best then winners[#winners + 1] = e end
        end
        -- Ничья: банк делится поровну (остаток — первому в списке).
        local share = math.floor(bank / #winners)
        local remainder = bank - share * #winners
        local won = {}
        for i, w in ipairs(winners) do
            local amount = share + (i == 1 and remainder or 0)
            won[w.pid] = amount
        end
        -- Проигравшие теряют ставку; победители получают долю банка.
        for pid, b in pairs(bets) do
            local stake = math.min(b.stake, math.max(scores[pid] or 0, MIN_STAKE))
            if won[pid] then
                add_score(pid, won[pid])
                lines[#lines + 1] = player_name(pid) .. " выигрывает " .. won[pid] .. " (прогноз " .. b.guess .. ")"
            else
                add_score(pid, -stake)
                lines[#lines + 1] = player_name(pid) .. " теряет " .. stake
            end
        end
        table.insert(lines, 1, "Реальное число: " .. actual .. (side and (" · сторона: " .. option_label(side)) or ""))
    end

    render_screen({ type = "text_display", title = "Итоги ставок", text = table.concat(lines, "\n") })
    render_player("*", { type = "text_display", title = "Итоги на экране!", text = "Реальное число: " .. actual })
    host_buttons({ { id = "finish", label = "Завершить раунд" } })
end

function on_start()
    phase = "choice"
    choices = {}
    bets = {}
    scores = {}
    for _, p in ipairs(players) do scores[p.id] = p.score or 0 end

    render_screen({ type = "text_display", title = "Ставки", text = question })
    host_buttons({ { id = "stake", label = "Перейти к ставкам" } })
    render_player("*", { type = "button_grid", buttons = options })
    start_timer(CHOICE_SECONDS)
end

function on_player_action(player_id, payload)
    if phase == "choice" and payload.choice then
        for _, o in ipairs(options) do
            if o.id == payload.choice then
                choices[player_id] = payload.choice
                render_player(player_id, { type = "text_display", title = "Выбор принят!", text = option_label(payload.choice) })
            end
        end
    elseif phase == "stake" and payload.stake and payload.guess then
        local bank = scores[player_id] or 0
        local stake = math.floor(tonumber(payload.stake) or 0)
        local guess = math.floor(tonumber(payload.guess) or -1)
        stake = math.max(MIN_STAKE, math.min(stake, math.max(bank, MIN_STAKE)))
        if guess >= 0 and guess <= MAX_NUMBER then
            bets[player_id] = { stake = stake, guess = guess }
            render_player(player_id, { type = "text_display", title = "Ставка принята!", text = "Ставка: " .. stake .. " · прогноз: " .. guess })
        end
    end
end

function on_host_action(action, payload)
    if action == "stake" and phase == "choice" then
        begin_stake()
    elseif action:sub(1, 5) == "side:" and phase == "stake" then
        -- Ведущий выбрал победившую сторону; теперь ждём реальное число.
        pending_side = action:sub(6)
        render_host({
            type = "text_input",
            prompt = "Реальное число (0.." .. MAX_NUMBER .. "), победил(а): " .. option_label(pending_side),
            max_length = 3,
        })
    elseif action == "resolve" and phase == "stake" then
        -- payload = { number, side } (прямой вызов) или { text = "<число>" }
        -- (TextInput после выбора стороны «side:<id>»).
        local p = payload or {}
        local side = p.side or pending_side
        local number = p.number
        if number == nil and p.text ~= nil then number = tonumber(p.text) end
        if side and number then
            resolve({ number = number, side = side })
        else
            render_host({
                type = "text_input",
                prompt = "Введите число 0.." .. MAX_NUMBER .. (side and (" (победил(а): " .. option_label(side) .. ")") or ""),
                max_length = 3,
            })
        end
    elseif action == "finish" and phase == "results" then
        finish_round()
    end
end

function on_timer_end()
    if phase == "choice" then
        begin_stake()
    elseif phase == "stake" then
        -- Без ввода ведущего итоги не подвести: ждём кнопку «Подвести итоги».
        render_screen({ type = "text_display", title = "Ставки закрыты", text = "Ведущий, введите реальное число и подведите итоги" })
    end
end
