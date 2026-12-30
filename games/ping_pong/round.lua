-- Тестовый раунд «пинг-понг»: проверяет полный цикл
-- Lua -> Rust -> клиент -> действие игрока -> Rust -> Lua.
--
-- Игрок нажимает «Пинг» -> сервер вызывает on_player_action -> скрипт отвечает
-- «Понг» на телефон игрока, показывает счёт на ТВ и начисляет очки.
-- Ведущий может завершить раунд кнопкой «Финиш».

local scoring = (config or {}).scoring or {}
local PER_PING = scoring.per_ping or 10
local pings = 0

function on_start()
    render_screen({ type = "text_display", title = "Пинг-понг", text = "Нажмите Пинг на телефоне!" })
    render_host({ type = "button_grid", buttons = { { id = "finish", label = "Финиш" } } })
    render_player("*", { type = "button_grid", buttons = { { id = "ping", label = "Пинг" } } })
end

function on_player_action(player_id, payload)
    -- SDUI button_grid sends {choice = id}; {action} kept for raw test clients.
    if payload.choice == "ping" or payload.action == "ping" then
        pings = pings + 1
        add_score(player_id, PER_PING)
        render_player(player_id, { type = "text_display", title = "Понг!", text = "Вы нажали Пинг #" .. pings })
        render_screen({ type = "text_display", title = "Пинг-понг", text = "Всего пингов: " .. pings })
    end
end

function on_host_action(action, payload)
    if action == "finish" then
        finish_round()
    end
end

