local hero = {}

local FULL = 100
local WAIT = 0.22
local RANGE = 60

function hero.start(self: Script)
    local data = self.entity.Data
    data.hero = true
    data.health = data.health or FULL
    data.coins = data.coins or 0
    data.potions = data.potions or 0
    self.home = self.entity:position()
    self.wait = 0
end

function hero.tick(self: Script, dt: number)
    local entity = self.entity
    if entity.Data.health <= 0 then
        entity.Data.health = FULL
        entity.Transform.translation = self.home
        entity:send("fell", nil, entity)
        return
    end
    self.wait = math.max(self.wait - dt, 0)
    local input = entity:input()
    if input and input:held("fire") and self.wait == 0 then
        self.wait = WAIT
        self:shoot(input)
    end
end

function hero.shoot(self: Script, input: Input)
    local entity = self.entity
    local from = entity:eyes()
    local hit = world.cast(from, input:aim(), RANGE, { ignore = entity, seen_by = entity })
    local to = if hit then hit.position else from + input:aim() * RANGE
    entity:send("shot", { from = entity:position() + vector.create(0, 1.3, 0), to = to })
    sound.play("sounds/shot.wav", from, 0.5)
    if hit and hit.entity.Data.enemy then
        hit.entity.Data.health -= 1
        entity:send("hit", nil, entity)
    end
end

function hero.message(self: Script, name: string, _, player: Entity?)
    local data = self.entity.Data
    if player ~= self.entity then
        return
    end
    if name == "drink" and data.potions > 0 and data.health < FULL then
        data.potions -= 1
        data.health = math.min(data.health + 50, FULL)
    elseif name == "leave" then
        game.load("main.scene.ron")
    end
end

return hero
