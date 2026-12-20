local mover = {}

function mover.move(self: Mover, input: Input, dt: number)
    local direction = input:direction()
    self:walk(direction * 5, 50)
    self:fall()
    self:turn(direction, 720)
    if self.grounded and input:pressed("jump") then
        self:jump(1.2)
    end
end

return mover
