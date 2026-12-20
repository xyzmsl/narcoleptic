local coin = {}

function coin:touched(other)
    if not other.Character then
        return
    end
    other.Data.coins = (other.Data.coins or 0) + 1
    sound.play("sounds/coin.wav", self.entity:position(), 0.6)
    self.entity:destroy()
end

return coin
