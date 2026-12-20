local coin = {}

local SPEED = 120
local UP = vector.create(0, 1, 0)

function coin:start()
    self.looks = world.spawn({
        Parent = self.entity,
        MeshRenderer = { file = "props.glb", mesh = "Coin" },
        Transform = {},
    })
end

function coin:tick()
    self.looks.Transform.rotation = rotation.around(UP, world.time() * SPEED % 360)
end

return coin
