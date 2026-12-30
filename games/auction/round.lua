local cfg = config or {}
local category = cfg.category or "новогодних фильмов"
local default_stake = tonumber((cfg.scoring or {}).default_stake) or 100
local phase, selected, current = "select", nil, nil

local function player_name(id)
    for _, p in ipairs(players) do if p.id == id then return p.name end end
    return id
end
local function choose_buttons()
    local buttons = {}
    for _, p in ipairs(players) do buttons[#buttons + 1] = { id = "bid:" .. p.id, label = p.name .. " — записать ставку" } end
    buttons[#buttons + 1] = { id = "finish", label = "Завершить раунд" }
    render_host({ type = "button_grid", title = "Аукцион: " .. category, buttons = buttons })
end
function on_start()
    render_screen({ type = "text_display", title = "Аукцион", text = "Кто назовёт больше " .. category .. " за 30 секунд?" })
    choose_buttons()
end
function on_host_action(action, payload)
    if action == "finish" and phase ~= "done" then finish_round(); return end
    if action:sub(1, 4) == "bid:" and phase == "select" then
        selected = action:sub(5); phase = "entry"
        render_host({ type = "text_input", title = player_name(selected), prompt = "Введите ставку очками (например, 100)", max_length = 12 })
    elseif action == "resolve" and phase == "entry" then
        local stake = tonumber(payload and payload.text)
        if not stake or stake <= 0 or stake % 1 ~= 0 then
            render_host({ type = "text_input", title = player_name(selected), prompt = "Введите целую положительную ставку", max_length = 12 }); return
        end
        current = { player = selected, stake = stake }; phase = "result"
        render_screen({ type = "text_display", title = "Аукцион", text = player_name(selected) .. " ставит " .. stake .. " очков\nКатегория: " .. category .. "\n30 секунд!" })
        render_host({ type = "button_grid", title = "Результат", buttons = {
            { id = "success", label = "Уложился — x2" }, { id = "fail", label = "Не уложился — потеря ставки" },
        } })
    elseif (action == "success" or action == "fail") and phase == "result" then
        local delta = action == "success" and current.stake * 2 or -current.stake
        add_score(current.player, delta)
        render_player("*", { type = "text_display", title = "Результат", text = player_name(current.player) .. (action == "success" and (" получает +" .. delta .. " очков") or " теряет ставку") })
        phase = "select"; current = nil; choose_buttons()
    end
end
