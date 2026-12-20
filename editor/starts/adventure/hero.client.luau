local hero = {}

local MARK = 0.12
local TRACE = 0.05

function hero.start(self: Script)
    self.mark = 0
    self.traces = {}
end

function hero.tick(self: Script, dt: number)
    for trace, left in self.traces do
        self.traces[trace] = left - dt
        if left <= 0 then
            self.traces[trace] = nil
            trace:destroy()
        end
    end
    if self.entity ~= world.player() then
        return
    end
    self.mark -= dt
    if self.mark > 0 then
        ui.show("mark", ui.text("×", { size = 54, color = "#ffd75e" }))
    else
        ui.hide("mark")
    end
    if self.told and world.time() - self.told > 3 then
        self.told = nil
        screen.show("fell", nil)
    end
    self:status()
    if input:pressed("menu") then
        self:pause()
    elseif input:pressed("bag") then
        self:bag()
    end
end

function hero.status(self: Script)
    local data = self.entity.Data
    local wait = self.entity.CharacterState.wait or 0
    ui.show("status", ui.column({
        width = 340,
        background = "#10141ccc",
        ui.text(`Health {math.max(data.health or 0, 0)}`, { size = 20 }),
        ui.bar((data.health or 0) / 100, { height = 20, color = "#e0565b" }),
        ui.bar(1 - wait / 0.9, { height = 8, color = "#5aa9e6" }),
        ui.text(`Coins {data.coins or 0}     Potions {data.potions or 0}`, { size = 20 }),
    }), { at = "bottom left" })
end

function hero.pause(self: Script)
    local function close()
        ui.hide("pause")
    end
    ui.show("pause", ui.column({
        width = 380,
        gap = 12,
        background = "#10141cee",
        ui.text("Paused", { size = 44, align = "center" }),
        ui.button("Go on", close),
        ui.button("Back to the title", function()
            self.entity:send("leave")
        end),
        ui.button("Quit", game.quit),
    }), { menu = true, dim = 0.4, cancelled = close })
end

function hero.bag(self: Script)
    local data = self.entity.Data
    local function close()
        ui.hide("bag")
    end
    local function item(name, count, color, clicked)
        return ui.button(ui.column({
            align = "center",
            ui.stack({ width = 70, height = 70, background = color, radius = 35 }),
            ui.text(name, { size = 20 }),
            ui.text(count, { size = 18, color = "#aab4c8" }),
        }), clicked, { width = 150, height = 160, disabled = count == 0 })
    end
    ui.show("bag", ui.column({
        gap = 16,
        background = "#10141cee",
        ui.text("Bag", { size = 36 }),
        ui.grid({
            columns = 2,
            item("Potion", data.potions or 0, "#e0565b", function()
                self.entity:send("drink")
                close()
            end),
            item("Coins", data.coins or 0, "#ffd75e", close),
        }),
        ui.text("A potion heals half of your health", { size = 18, color = "#aab4c8" }),
    }), { menu = true, dim = 0.3, cancelled = close })
end

function hero.message(self: Script, name: string, data: any)
    if name == "shot" then
        local way = data.to - data.from
        local length = vector.magnitude(way)
        if length < 0.5 then
            return
        end
        local trace = world.spawn({
            MeshRenderer = { file = "shapes", mesh = "Box" },
            Transform = {
                translation = data.from + way * 0.5,
                rotation = rotation.towards(way),
                scale = vector.create(0.03, 0.03, length),
            },
        })
        self.traces[trace] = TRACE
    elseif name == "hit" then
        self.mark = MARK
    elseif name == "fell" then
        screen.show("fell", "You were beaten. Try again!")
        self.told = world.time()
    end
end

return hero
