local cfg = config or {}
local scoring = cfg.scoring or {}
local truth_points = tonumber(scoring.per_truth) or 100
local bluff_points = tonumber(scoring.per_bluff) or 50
local phase, answers, votes, answer_index = "input", {}, {}, nil
local notified_all_answers = false

local function host(buttons, title)
    render_host({ type = "button_grid", title = title, buttons = buttons })
end

local function statement()
    return cfg.statement or "В новогоднюю ночь учёные обнаружили ___ на городской ёлке."
end

local function reveal()
    phase = "vote"
    local answer_ids = {}
    for id in pairs(answers) do answer_ids[#answer_ids + 1] = id end
    table.sort(answer_ids)
    answer_index = #answer_ids + 1
    local choices = {}
    for _, id in ipairs(answer_ids) do choices[#choices + 1] = answers[id] end
    choices[#choices + 1] = cfg.answer or "снежного эльфа"
    for i = #choices, 2, -1 do
        local j = math.random(i)
        choices[i], choices[j] = choices[j], choices[i]
    end
    local lines = { statement(), table.concat(choices, "\n\n") }
    render_screen({ type = "text_display", title = "Варианты ответа", text = table.concat(lines, "\n\n") })
    for _, p in ipairs(players) do
        local buttons = {}
        for _, answer in ipairs(choices) do
            buttons[#buttons + 1] = { id = answer == (cfg.answer or "снежного эльфа") and "truth" or "fake:" .. answer, label = answer }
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
        elseif choice:sub(1, 5) == "fake:" then
            local answer = choice:sub(6)
            for id, submitted in pairs(answers) do
                if submitted == answer then bluff_votes[id] = (bluff_votes[id] or 0) + 1 end
            end
        end
    end
    for id, count in pairs(bluff_votes) do add_score(id, count * bluff_points) end
    for id, choice in pairs(votes) do if choice == "truth" then add_score(id, truth_points) end end
    local lines = { "Правильный ответ: " .. (cfg.answer or "снежного эльфа"), "Правду угадали: " .. truth_votes }
    for _, id in ipairs((function()
        local ids = {}
        for answer_id in pairs(bluff_votes) do ids[#ids + 1] = answer_id end
        table.sort(ids)
        return ids
    end)()) do
        lines[#lines + 1] = answers[id] .. " — купились: " .. bluff_votes[id]
    end
    local text = table.concat(lines, "\n")
    render_screen({ type = "text_display", title = "Итоги Блеф-клуба", text = text })
    render_player("*", { type = "text_display", title = "Итоги", text = text })
    host({ { id = "finish", label = "Завершить раунд" } }, "Итоги")
end

function on_start()
    phase, answers, votes, answer_index = "input", {}, {}, nil
    notified_all_answers = false
    render_screen({ type = "text_display", title = "Блеф-клуб", text = statement() })
    render_player("*", { type = "text_input", prompt = "Ваш правдоподобный вариант", max_length = 120 })
    host({ { id = "reveal", label = "Показать варианты" } })
end

function on_player_action(id, payload)
    if phase == "input" and payload.text and payload.text ~= "" then
        local is_new_answer = answers[id] == nil
        answers[id] = payload.text
        render_player(id, { type = "text_display", title = "Вариант принят", text = "Ждём раскрытия." })
        local received, total = 0, #players
        for _ in pairs(answers) do received = received + 1 end
        render_host({ type = "button_grid", title = received == total and "Все ответы получены!" or "Ответы: " .. received .. " из " .. total, buttons = {
            { id = "reveal", label = "Показать варианты" },
        } })
        if is_new_answer and received == total and not notified_all_answers then
            notified_all_answers = true
            render_host({ type = "text_display", title = "Все ответы получены", text = "Можно показывать варианты." })
        end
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
