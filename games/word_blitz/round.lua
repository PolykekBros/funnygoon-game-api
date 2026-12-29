-- «Словесный блиц на выбывание» (Word Blitz).
-- Механика: телефоны не задействованы (показывают заставку).
-- TV: сетка аватарок (player_list). Ведущий называет категорию,
-- игроки по кругу называют слова; не назвал — ведущий жмёт «Выбыл».
-- Последний оставшийся получает финальный бонус от скрипта.
-- Таймеров нет: темп задаёт ведущий.
--
-- config: scoring.survivor_bonus, category.

local cfg = config or {}
local scoring = cfg.scoring or {}
local BONUS = scoring.survivor_bonus or 300
local CATEGORY = cfg.category or "Назовите слово на последнюю букву предыдущего!"

local phase = "playing"
local alive = {}     -- player_id -> true
local order = {}     -- порядок ходов (все игроки)
local eliminated = {}-- player_id -> true (для отображения статуса)

local function host_buttons()
    local buttons = {}
    for _, pid in ipairs(order) do
        if alive[pid] then
            local name = pid
            for _, p in ipairs(players) do
                if p.id == pid then name = p.name break end
            end
            buttons[#buttons + 1] = { id = "out:" .. pid, label = name .. " — выбыл" }
        end
    end
    render_host({ type = "button_grid", buttons = buttons })
end

local function alive_count()
    local n = 0
    for _ in pairs(alive) do n = n + 1 end
    return n
end

local function render_grid()
    local list = {}
    for _, pid in ipairs(order) do
        local name, emoji = pid, "🙂"
        for _, p in ipairs(players) do
            if p.id == pid then name, emoji = p.name, p.emoji break end
        end
        list[#list + 1] = { id = pid, name = name, emoji = emoji, is_active = alive[pid] == true }
    end
    render_screen({ type = "player_list", title = CATEGORY, players = list })
end

local function end_game(winner)
    phase = "done"
    if winner then
        add_score(winner, BONUS)
        play_sound("win")
        local name = winner
        for _, p in ipairs(players) do
            if p.id == winner then name = p.name break end
        end
        render_screen({ type = "text_display", title = "Победитель: " .. name, text = "+" .. BONUS .. " очков за стойкость!" })
    else
        render_screen({ type = "text_display", title = "Никто не выжил", text = "Бонус не достался никому!" })
    end
    render_grid()
    render_host({ type = "button_grid", buttons = { { id = "finish", label = "Завершить раунд" } } })
end

function on_start()
    phase = "playing"
    alive = {}
    order = {}
    eliminated = {}
    for _, p in ipairs(players) do
        order[#order + 1] = p.id
        alive[p.id] = true
    end
    if #order == 0 then
        finish_round()
        return
    end
    render_player("*", { type = "text_display", title = "Словесный блиц", text = "Телефоны отдыхают — играем голосом!" })
    render_grid()
    host_buttons()
    play_sound("tick")
end

function on_player_action(player_id, payload)
    -- Телефоны не задействованы в этом раунде.
end

function on_host_action(action, payload)
    if phase == "playing" then
        if action:sub(1, 4) == "out:" then
            local pid = action:sub(5)
            if alive[pid] then
                alive[pid] = nil
                eliminated[pid] = true
                play_sound("fail")
                render_grid()
                host_buttons()
                if alive_count() == 1 then
                    local winner = next(alive)
                    end_game(winner)
                elseif alive_count() == 0 then
                    end_game(nil)
                end
            end
        end
    elseif action == "finish" and phase == "done" then
        finish_round()
    end
end

