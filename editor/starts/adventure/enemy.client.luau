local enemy = {}

function enemy.tick(self: Script)
    local health = self.entity.Data.health or 4
    ui.show(tostring(self.entity), ui.bar(health / 4, { width = 90, height = 10, color = "#e0565b" }), {
        over = self.entity,
        offset = vector.create(0, 2.1, 0),
    })
end

return enemy
