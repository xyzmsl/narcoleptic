local title = {}

function title.start(self: Script)
    self.angle = 0
    self:show()
    self.entity:send("ready")
end

function title.message(self: Script, name: string, data: any)
    if name == "saved" then
        self.found = data.found
        self.won = data.won
        self:show()
    end
end

function title.show(self: Script)
    local function ask(name)
        return function()
            self.entity:send(name)
        end
    end
    local text = if self.won then `You made it, with {self.won} coins!` else "Beat the guards and find the gate"
    ui.show("title", ui.column({
        width = 460,
        gap = 14,
        ui.text("Two islands", { size = 76, align = "center" }),
        ui.text(text, { align = "center", color = "#dfe6f2" }),
        ui.space(16),
        if self.found then ui.button("Continue", ask("continue")) else false,
        ui.button("New game", ask("new")),
        ui.button(if self.help then "Hide the controls" else "Controls", function()
            self.help = not self.help
            self:show()
        end),
        ui.button("Quit", game.quit),
        if self.help
            then ui.text(
                "WASD: run, Space: jump (twice), Shift: dash\nLeft mouse: shoot, Right mouse: aim\nE: use, B: bag, Esc: pause",
                { size = 20, align = "center" }
            )
            else false,
    }), { menu = true })
end

function title.frame(self: Script, dt: number)
    self.angle += dt * 4
    local turn = rotation.around(vector.create(0, 1, 0), self.angle)
    local place = turn * vector.create(0, 7, 20)
    camera.set(place, rotation.towards(vector.create(0, 1, 0) - place), 55)
end

return title
