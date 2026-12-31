local cfg = config or {}
local LIMIT = 1000000000
local function whole(value, max)
    local n = tonumber(value)
    if n and n >= 0 and n <= max and n % 1 == 0 then return math.floor(n) end
end
local min_stake = math.max(1, whole(cfg.min_stake, LIMIT) or 10)
local bonus = whole((cfg.scoring or {}).winner_bonus, LIMIT) or 0
local question, actual
local phase, bets, scores = "bet", {}, {}
local notified_all_bets = false
local function ballot(id, error_text)
    render_player(id, { type = "betting_control", prompt = question, min = min_stake,
        max = scores[id], bank = scores[id], max_number = LIMIT, error = error_text })
end
local function remote()
    local lines = {}
    for _, p in ipairs(players) do
        local b = bets[p.id]
        lines[#lines + 1] = p.name .. (b and (": ответ " .. b.guess .. ", ставка " .. b.stake) or ": не ответил(а)")
    end
    render_host({ type = "button_grid", title = question, text = table.concat(lines, "\n"),
        buttons = { { id = "resolve", label = "Подвести итоги" } } })
end
function on_start()
    notified_all_bets = false
    local item = questions and #questions > 0 and questions[math.random(#questions)]
    question = (item and item.text) or "Сколько секунд длится последний час уходящего года?"
    actual = (item and whole(item.answer, LIMIT)) or 3600
    if type(cfg.question) == "string" and whole(cfg.answer, LIMIT) then
        question, actual = cfg.question, whole(cfg.answer, LIMIT)
    end
    render_screen({ type = "text_display", title = "Ставки", text = question })
    for _, p in ipairs(players) do
        scores[p.id] = math.max(0, p.score or 0)
        ballot(p.id)
    end
    remote()
end
function on_score_changed(id, score)
    if phase ~= "bet" or scores[id] == nil then return end
    scores[id] = math.max(0, score)
    local b = bets[id]
    if b and b.stake <= scores[id] then return end
    if b then bets[id] = nil; remote() end
    ballot(id, b and "Баланс уменьшился. Сделайте новую ставку." or nil)
end
function on_player_action(id, payload)
    if phase ~= "bet" or scores[id] == nil or bets[id] then return end
    local guess, stake = whole(payload.guess, LIMIT), whole(payload.stake, scores[id])
    if not guess or not stake or stake < min_stake then
        ballot(id, "Проверьте ответ и сумму ставки."); return
    end
    bets[id] = { guess = guess, stake = stake }
    render_player(id, { type = "text_display", title = "Ставка принята!", text = "Ответ: " .. guess .. " · ставка: " .. stake })
    local received, total = 0, #players
    for _ in pairs(bets) do received = received + 1 end
    remote()
    if received == total and not notified_all_bets then
        notified_all_bets = true
        render_host({ type = "text_display", title = "Все ответы получены", text = "Можно подвести итоги." })
    end
end
local function resolve()
    phase = "results"
    local best, bank, winners, won = math.huge, 0, {}, {}
    for _, p in ipairs(players) do
        local b = bets[p.id]
        if b then
            bank = bank + b.stake
            local distance = math.abs(b.guess - actual)
            if distance < best then
                best = distance
                winners = { p.id }
            elseif distance == best then
                winners[#winners + 1] = p.id
            end
        end
    end
    local lines = { "Правильный ответ: " .. actual }
    if #winners == 0 then lines[#lines + 1] = "Нет ставок." end
    for i, id in ipairs(winners) do
        won[id] = math.floor(bank / #winners) + (i <= bank % #winners and 1 or 0) + bonus
    end
    for _, p in ipairs(players) do
        local b = bets[p.id]
        if b then
            local delta = (won[p.id] or 0) - b.stake
            add_score(p.id, delta)
            lines[#lines + 1] = p.name .. ": " .. b.guess .. " · " .. string.format("%+d", delta)
        end
    end
    local text = table.concat(lines, "\n")
    render_screen({ type = "text_display", title = "Итоги ставок", text = text })
    render_player("*", { type = "text_display", title = "Итоги ставок", text = text })
    render_host({ type = "button_grid", title = "Итоги ставок", text = text, buttons = { { id = "finish", label = "Завершить раунд" } } })
end
function on_host_action(action)
    if action == "resolve" and phase == "bet" then resolve()
    elseif action == "finish" and phase == "results" then finish_round() end
end
