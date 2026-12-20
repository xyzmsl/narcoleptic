local gate = {}

function gate.used(self: Script, player: Entity)
    local next = self.entity.Data.next
    local data = player.Data
    local saved = { level = next, coins = data.coins, potions = data.potions }
    game.memory.saved = saved
    if next == "main.scene.ron" then
        save.delete("adventure")
        game.memory.won = data.coins
    else
        save.write("adventure", 2, saved)
    end
    for _, other in world.players() do
        other.Data.health = 100
    end
    game.load(next)
end

return gate
