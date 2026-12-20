local player = {}

function player:tick()
    if self.entity == world.player() then
        screen.show("coins", `Coins: {self.entity.Data.coins or 0}`)
    end
end

return player
