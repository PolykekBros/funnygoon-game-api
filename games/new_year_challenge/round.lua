local cfg = config or {}
local caption = cfg.caption or "Изобразите снеговика с картинки."
local images = {}
for _, url in ipairs(cfg.images or {}) do
    if type(url) == "string" and url ~= "" then images[#images + 1] = url end
end
if #images == 0 and cfg.image_url then images = { cfg.image_url } end
if #images == 0 then images = { "builtin:snowman" } end
local points = math.floor(math.max(0, math.min(1000000000, tonumber((cfg.scoring or {}).per_challenge) or 100)))
local participants_per_image = math.max(1, math.floor(tonumber(cfg.participants_per_image) or 1))
local phase, votes, candidates, performers, image_index = "preview", {}, {}, {}, 0
local target_count, role_index = 0, 0
local notified_all_votes = false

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

local function show_performer_controls()
    local buttons = {}
    for _, p in ipairs(performers) do
        local status = p.processed and (p.awarded and "начислено" or "пропущено") or "ожидает"
        buttons[#buttons + 1] = { id = "award:" .. p.id, label = p.name .. " — начислить очки (" .. status .. ")" }
        buttons[#buttons + 1] = { id = "skip:" .. p.id, label = p.name .. " — пропустить (" .. status .. ")" }
    end
    buttons[#buttons + 1] = { id = "complete", label = "Завершить обработку" }
    render_host({ type = "button_grid", title = "Отметьте каждого участника", buttons = buttons })
end

local function show_role_vote()
    votes = {}
    notified_all_votes = false
    local buttons = {}
    for _, p in ipairs(players) do
        local selected = false
        for _, performer in ipairs(performers) do
            if performer.id == p.id then selected = true; break end
        end

        if not selected then buttons[#buttons + 1] = { id = p.id, label = p.name } end
    end
    render_screen("Голосование " .. role_index .. " из " .. target_count .. ". Выберите участника для этой роли.")
    render_player("*", { type = "button_grid", title = "Выберите участника " .. role_index .. " из " .. target_count, buttons = buttons })
    controls({ id = "end_vote", label = "Подтвердить выбор" })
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
    for _, performer in ipairs(performers) do if performer.id == payload.choice then return end end
    votes[id] = payload.choice
    render_player(id, { type = "text_display", title = "Голос принят!", text = "Ждём итогов голосования." })
    if not notified_all_votes then
        local count = 0
        for _ in pairs(votes) do count = count + 1 end
        if count == #players then
            notified_all_votes = true
            render_host({ type = "text_display", title = "Все голоса получены", text = "Можно подтвердить выбор участника." })
        end
    end
end

function on_host_action(action)
    if action == "vote" and phase == "preview" then
        if #players == 0 then result("Нет участников."); return end
        phase, votes, performers = "vote", {}, {}
        target_count = math.min(participants_per_image, #players)
        role_index = 1
        show_role_vote()
    elseif action == "end_vote" and phase == "vote" then
        local counts, winner, highest = {}, nil, 0
        for _, id in pairs(votes) do counts[id] = (counts[id] or 0) + 1 end
        for _, p in ipairs(players) do
            local n = counts[p.id] or 0
            if n > highest then winner, highest = p, n end
        end
        if not winner then result("Никто не проголосовал за участника " .. role_index .. "."); return end
        performers[#performers + 1] = winner
        if role_index < target_count then
            role_index = role_index + 1
            notified_all_votes = false
            show_role_vote()
            return
        end
        phase = "perform"
        local names = {}
        for _, p in ipairs(performers) do
            names[#names + 1] = p.name
        end
        local text = table.concat(names, ", ") .. " выполняют задание\n" .. caption
        screen(text)
        render_player("*", { type = "text_display", title = "Исполнители выбраны", text = text })
        show_performer_controls()
    elseif phase == "perform" and action:sub(1, 6) == "award:" then
        local id = action:sub(7)
        for _, p in ipairs(performers) do
            if p.id == id and not p.processed then
                add_score(id, points)
                p.processed = true
                p.awarded = true
                break
            end
        end
        show_performer_controls()
    elseif phase == "perform" and action:sub(1, 5) == "skip:" then
        local id = action:sub(6)
        for _, p in ipairs(performers) do
            if p.id == id and not p.processed then p.processed = true; p.awarded = false; break end
        end
        show_performer_controls()
    elseif action == "complete" and phase == "perform" then
        for _, p in ipairs(performers) do if not p.processed then return end end
        result("Все участники задания обработаны.")
    elseif action == "finish" and phase == "results" then
        if image_index < #images then
            image_index = image_index + 1
            phase, votes, performers = "preview", {}, {}
            screen(caption)
            controls({ id = "vote", label = "Начать голосование" })
        else
            finish_round()
        end
    end
end
