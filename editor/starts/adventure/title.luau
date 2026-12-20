local title = {}

local function read()
    local data, version = save.read("adventure")
    if data and version == 1 then
        data.potions = 0
    end
    return data
end

function title.message(self: Script, name: string)
    local saved = read()
    if name == "ready" then
        self.entity:send("saved", { found = saved ~= nil, won = game.memory.won })
    elseif name == "continue" and saved then
        game.memory.saved = saved
        game.load(saved.level)
    elseif name == "new" then
        game.memory.saved = nil
        game.memory.won = nil
        game.load("island.scene.ron")
    end
end

return title
