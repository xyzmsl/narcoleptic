local score = {}

function score.tick(self: Script)
    if self.entity ~= world.player() then
        return
    end
    local left = 0
    for _, entity in world.each("Name") do
        if string.find(entity.Name, "^Coin") then
            left += 1
        end
    end
    local coins = self.entity.Data.coins or 0
    screen.show("score", if left > 0 then `Coins: {coins}, {left} left` else `All done! You found {coins} coins`)
end

return score
