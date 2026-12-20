local door = {}

local OPEN_ANGLE = 95
local SPEED = 140
local UP = vector.create(0, 1, 0)

function door:start()
    local data = self.entity.Data
    data.angle = data.angle or 0
    data.target = data.target or 0
    self.closed = self.entity.Transform.rotation * rotation.around(UP, -data.angle)
end

function door:used(player)
    local data = self.entity.Data
    if data.target ~= 0 then
        data.target = 0
        self.entity.Usable = "Open"
    else
        local outwards = self.closed * vector.create(0, 0, 1)
        local side = vector.dot(player:position() - self.entity:position(), outwards)
        data.target = if side > 0 then OPEN_ANGLE else -OPEN_ANGLE
        self.entity.Usable = "Close"
    end
    sound.play("sounds/door.wav", self.entity:position(), 0.8)
end

function door:tick(dt)
    local data = self.entity.Data
    local left = data.target - data.angle
    if left == 0 then
        return
    end
    local step = SPEED * dt
    data.angle += math.clamp(left, -step, step)
    self.entity.Transform.rotation = self.closed * rotation.around(UP, data.angle)
end

return door
