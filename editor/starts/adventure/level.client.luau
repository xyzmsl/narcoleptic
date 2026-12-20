local level = {}

function level.tick(self: Script)
    local left = self.entity.Data.left or 0
    screen.show("goal", if left > 0 then `Guards left: {left}` else "The gate is open")
end

return level
