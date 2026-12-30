local cfg = config or {}
local caption = cfg.caption or "Изобразите снеговика с картинки."
local images = {}
for _, url in ipairs(cfg.images or {}) do
    if type(url) == "string" and url ~= "" then images[#images + 1] = url end
end
if #images == 0 and cfg.image_url then images = { cfg.image_url } end
if #images == 0 then images = { "builtin:snowman" } end
local points = math.floor(math.max(0, math.min(1000000000, tonumber((cfg.scoring or {}).per_challenge) or 100)))
local phase, votes, candidates, performer, image_index = "preview", {}, {}, nil, 0

local function controls(...)
    render_host({ type = "button_grid", buttons = { ... } })
end

local function screen(text)
    render_screen({ type = "text_display", title = "Новогодний вызов " .. image_index .. "/" .. #images, text = text, image_url = images[image_index] })
end

local function result(text)
    phase = "results"
    screen(text)
    render_player("*", { type = "text_display", title = "Итоги задания", text = text })
    controls({ id = "finish", label = "Завершить раунд" })
end

function on_start()
    image_index = 1
    for _, p in ipairs(players) do candidates[p.id] = p end
    screen(caption)
    render_player("*", { type = "text_display", title = "Новогодний вызов", text = "Смотрите задание на экране." })
    controls({ id = "vote", label = "Начать голосование" })
end

function on_player_action(id, payload)
    if phase ~= "vote" or not candidates[id] or votes[id] or not candidates[payload.choice] then return end
    votes[id] = payload.choice
    render_player(id, { type = "text_display", title = "Голос принят!", text = "Ждём итогов голосования." })
end

function on_host_action(action)
    if action == "vote" and phase == "preview" then
        if #players == 0 then result("Нет участников."); return end
        phase = "vote"
        local buttons = {}
        for _, p in ipairs(players) do buttons[#buttons + 1] = { id = p.id, label = p.name } end
        render_player("*", { type = "button_grid", title = "Кто выполнит задание?", buttons = buttons })
        controls({ id = "end_vote", label = "Завершить голосование" })
    elseif action == "end_vote" and phase == "vote" then
        local counts, highest, leaders = {}, 0, {}
        for _, id in pairs(votes) do counts[id] = (counts[id] or 0) + 1 end
        for _, p in ipairs(players) do
            local n = counts[p.id] or 0
            if n > highest then highest, leaders = n, {} end
            if n > 0 and n == highest then leaders[#leaders + 1] = p end
        end
        if #leaders == 0 then result("Никто не проголосовал."); return end
        performer, phase = leaders[math.random(#leaders)], "perform"
        local text = performer.name .. " выполняет задание (" .. highest .. " гол.)\n" .. caption
        if #leaders > 1 then text = "Ничья: исполнитель выбран жеребьёвкой.\n" .. text end
        screen(text)
        render_player("*", { type = "text_display", title = "Исполнитель выбран", text = text })
        render_host({ type = "button_grid", title = performer.name .. " выполняет задание", buttons = {
            { id = "award", label = "Начислить очки" }, { id = "skip", label = "Не начислять очки" },
        } })
    elseif (action == "award" or action == "skip") and phase == "perform" then
        if action == "award" then add_score(performer.id, points) end
        result(performer.name .. (action == "award" and (": +" .. points .. " очков") or ": очки не начислены"))
    elseif action == "finish" and phase == "results" then
        if image_index < #images then
            image_index = image_index + 1
            phase, votes, performer = "preview", {}, nil
            screen(caption)
            controls({ id = "vote", label = "Начать голосование" })
        else
            finish_round()
        end
    end
end
