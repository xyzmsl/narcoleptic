local pickup = {}

function pickup.touched(self: Script, other: Entity)
    if not other.Data.hero then
        return
    end
    local item = self.entity.Data.item or "coins"
    other.Data[item] = (other.Data[item] or 0) + 1
    sound.play("sounds/coin.wav", self.entity:position(), 0.6)
    self.entity:destroy()
end

return pickup
