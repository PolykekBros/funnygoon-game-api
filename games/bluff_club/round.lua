local cfg = config or {}
local scoring = cfg.scoring or {}
local truth_points = tonumber(scoring.per_truth) or 100
local bluff_points = tonumber(scoring.per_bluff) or 50
local phase, answers, votes = "input", {}, {}

local function host(buttons, title)
    render_host({ type = "button_grid", title = title, buttons = buttons })
end

local function statement()
    return cfg.statement or "В новогоднюю ночь учёные обнаружили ___ на городской ёлке."
end

local function reveal()
    phase = "vote"
    local lines = { statement() }
    for id, answer in pairs(answers) do lines[#lines + 1] = "fake:" .. id .. " — " .. answer end
    lines[#lines + 1] = "truth — " .. (cfg.answer or "снежного эльфа")
    render_screen({ type = "text_display", title = "Варианты ответа", text = table.concat(lines, "\n\n") })
    for _, p in ipairs(players) do
        local buttons = { { id = "truth", label = "Правильный вариант" } }
        for id, answer in pairs(answers) do
            if id ~= p.id then buttons[#buttons + 1] = { id = "fake:" .. id, label = answer } end
        end
        render_player(p.id, { type = "button_grid", title = "Кто сказал правду?", buttons = buttons })
    end
    host({ { id = "tally", label = "Подвести итоги" } }, "Голосование")
end

local function tally()
    phase = "results"
    local truth_votes, bluff_votes = 0, {}
    for _, choice in pairs(votes) do
        if choice == "truth" then truth_votes = truth_votes + 1
        else local id = choice:sub(6); bluff_votes[id] = (bluff_votes[id] or 0) + 1 end
    end
    for id, count in pairs(bluff_votes) do add_score(id, count * bluff_points) end
    for id, choice in pairs(votes) do if choice == "truth" then add_score(id, truth_points) end end
    local lines = { "Правильный ответ: " .. (cfg.answer or "снежного эльфа"), "Правду угадали: " .. truth_votes }
    for id, count in pairs(bluff_votes) do lines[#lines + 1] = answers[id] .. " — купились: " .. count end
    local text = table.concat(lines, "\n")
    render_screen({ type = "text_display", title = "Итоги Блеф-клуба", text = text })
    render_player("*", { type = "text_display", title = "Итоги", text = text })
    host({ { id = "finish", label = "Завершить раунд" } }, "Итоги")
end

function on_start()
    phase, answers, votes = "input", {}, {}
    render_screen({ type = "text_display", title = "Блеф-клуб", text = statement() })
    render_player("*", { type = "text_input", prompt = "Ваш правдоподобный вариант", max_length = 120 })
    host({ { id = "reveal", label = "Показать варианты" } })
end

function on_player_action(id, payload)
    if phase == "input" and payload.text and payload.text ~= "" then
        answers[id] = payload.text
        render_player(id, { type = "text_display", title = "Вариант принят", text = "Ждём раскрытия." })
        render_host({ type = "button_grid", title = "Ответы: " .. tostring((function() local n=0 for _ in pairs(answers) do n=n+1 end return n end)()) .. " из " .. #players, buttons = {
            { id = "reveal", label = "Показать варианты" },
        } })
    elseif phase == "vote" and type(payload.choice) == "string" and not votes[id] then
        votes[id] = payload.choice
        render_player(id, { type = "text_display", title = "Голос принят", text = "Ждём остальных." })
    end
end

function on_host_action(action)
    if action == "reveal" and phase == "input" then reveal()
    elseif action == "tally" and phase == "vote" then tally()
    elseif action == "finish" and phase == "results" then finish_round() end
end
