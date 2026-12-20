local hero = {}

local RUN = 6.5
local DASH = 17
local DASH_TIME = 0.18
local DASH_WAIT = 0.9
local JUMP = 1.5
local LATE_JUMP = 0.1
local EARLY_JUMP = 0.12

function hero.move(self: Mover, input: Input, dt: number)
    local state = self.state
    local direction = input:direction()
    state.air = if self.grounded then 0 else (state.air or 0) + dt
    state.wish = if input:pressed("jump") then EARLY_JUMP else math.max((state.wish or 0) - dt, 0)
    state.wait = math.max((state.wait or 0) - dt, 0)
    if self.grounded then
        state.jumps = 0
    end

    local first = state.air <= LATE_JUMP and state.jumps == 0
    if state.wish > 0 and (first or (state.jumps or 0) < 2) then
        state.jumps = if first then 1 else 2
        state.wish = 0
        self:jump(JUMP)
    end

    if input:pressed("dash") and state.wait == 0 then
        local way = if vector.magnitude(direction) > 0.1 then direction else self.rotation:forward()
        state.way = vector.normalize(way)
        state.dash = DASH_TIME
        state.wait = DASH_WAIT
    end
    if (state.dash or 0) > 0 then
        state.dash -= dt
        self.velocity = state.way * DASH
        self:turn(state.way)
        return
    end

    self:walk(direction * RUN, if self.grounded then 60 else 25)
    self:fall(if self.velocity.y < 0 then 1.7 else 1)
    if input:held("fire") or input:held("aim") then
        self:turn(input:aim(), 1080)
    else
        self:turn(direction, 720)
    end
end

return hero
