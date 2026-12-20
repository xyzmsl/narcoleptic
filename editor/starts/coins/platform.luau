local platform = {}

function platform.start(self: Script)
    self.from = self.entity.Transform.translation
    self.by = self.entity.Data.by or vector.create(0, 3, 0)
    self.seconds = self.entity.Data.seconds or 4
end

function platform.tick(self: Script)
    local part = 0.5 - 0.5 * math.cos(world.time() / self.seconds * math.pi)
    self.entity.Transform.translation = self.from + self.by * part
end

return platform
