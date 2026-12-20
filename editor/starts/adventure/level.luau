local level = {}

function level.start(self: Script)
    self.enemies = {}
    for _, spot in world.each("Name") do
        if spot.Name == "Enemy" then
            table.insert(self.enemies, world.spawn({
                Name = "Guard",
                Transform = { translation = spot:position() },
                MeshRenderer = { file = "shapes", mesh = "Person" },
                Character = { walk_speed = 1.5, run_speed = 3.2, faces = "Movement" },
                Scripts = { "scripts/enemy.luau", "scripts/enemy.client.luau" },
            }))
        end
    end
    self.gate = world.find("Gate")
end

function level.joined(_: Script, player: Entity)
    local saved = game.memory.saved
    if saved then
        player.Data.coins = math.max(player.Data.coins or 0, saved.coins)
        player.Data.potions = math.max(player.Data.potions or 0, saved.potions)
    end
end

function level.tick(self: Script)
    local left = 0
    for _, enemy in self.enemies do
        if enemy:exists() then
            left += 1
        end
    end
    self.entity.Data.left = left
    if self.gate then
        self.gate.Usable = if left == 0 then "Go through the gate" else nil
    end
end

return level
