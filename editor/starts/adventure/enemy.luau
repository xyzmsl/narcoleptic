local enemy = {}

local SIGHT = 10
local REACH = 1.5
local HARM = 12
local PAUSE = 0.8
local LOWEST = -15
local UP = vector.create(0, 1, 0)
local TURNS = { 0, 35, -35, 70, -70, 110, -110 }

function enemy.start(self: Script)
    self.entity.Data.enemy = true
    self.entity.Data.health = 4
    self.pause = 0
    self.home = self.entity:position()
end

function enemy.target(self: Script): (Entity?, number)
    local here = self.entity:position()
    local best, closest = nil, SIGHT
    for _, other in world.near(here, SIGHT, { ignore = self.entity }) do
        local distance = vector.magnitude(other:position() - here)
        if other.Data.hero and distance < closest then
            best, closest = other, distance
        end
    end
    return best, closest
end

function enemy.around(self: Script, way: vector, target: Entity?): vector
    local entity = self.entity
    local search = { ignore = if target then { entity, target } else entity }
    local chest = entity:position() + UP * 0.9
    for _, turn in TURNS do
        local try = rotation.around(UP, turn) * way
        local wall = world.cast(chest, try, 1.1, search)
        local ground = world.cast(chest + try * 0.9, -UP, 5, search)
        if ground and not wall then
            return try
        end
    end
    return vector.zero
end

function enemy.tick(self: Script, dt: number)
    local entity = self.entity
    if entity.Data.health <= 0 or entity:position().y < LOWEST then
        sound.play("sounds/impact.wav", entity:position(), 0.8)
        entity:destroy()
        return
    end
    self.pause -= dt
    local target, distance = self:target()
    local goal = if target then target:position() else self.home
    local way = (goal - entity:position()) * vector.create(1, 0, 1)
    if target and distance < REACH then
        way = vector.zero
        if self.pause <= 0 then
            self.pause = PAUSE
            target.Data.health -= HARM
            sound.play("sounds/land.wav", goal, 1)
        end
    elseif vector.magnitude(way) < 0.3 then
        way = vector.zero
    else
        way = self:around(vector.normalize(way), target)
    end
    entity.CharacterInput = { direction = way, run = target ~= nil }
end

return enemy
