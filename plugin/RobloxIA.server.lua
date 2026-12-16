--!strict
-- Plugin Roblox IA : reçoit les ordres de l'appli de bureau (127.0.0.1:34872)
-- et les exécute dans la place ouverte. Chaque ordre s'annule avec Ctrl+Z.

local HttpService = game:GetService("HttpService")
local ChangeHistoryService = game:GetService("ChangeHistoryService")
local RunService = game:GetService("RunService")

-- Ne tourne qu'en mode édition (pas pendant Play/Run).
if RunService:IsRunning() then
	return
end

local BASE_URL = "http://127.0.0.1:34872"
local POLL_DELAY = 0.5

local toolbar = plugin:CreateToolbar("Roblox IA")
local button = toolbar:CreateButton("RobloxIA", "Connecter/déconnecter l'appli Roblox IA", "rbxassetid://4458901886", "Roblox IA")
button.ClickableWhenViewportHidden = true

local enabled = true
button:SetActive(enabled)
button.Click:Connect(function()
	enabled = not enabled
	button:SetActive(enabled)
	print(if enabled then "[Roblox IA] Connexion activée" else "[Roblox IA] Connexion en pause")
end)

local function v3(t: any, default: Vector3): Vector3
	if typeof(t) == "table" and #t == 3 then
		return Vector3.new(tonumber(t[1]) or 0, tonumber(t[2]) or 0, tonumber(t[3]) or 0)
	end
	return default
end

local handlers: { [string]: (args: any) -> string } = {}

handlers.ping = function(_args)
	return "pong depuis « " .. game.Name .. " »"
end

handlers.create_part = function(args)
	local part = Instance.new("Part")
	part.Name = tostring(args.name or "PartIA")
	part.Size = v3(args.size, Vector3.new(4, 1, 4))
	part.Position = v3(args.position, Vector3.new(0, 5, 0))
	part.Anchored = args.anchored ~= false
	if typeof(args.color) == "table" and #args.color == 3 then
		part.Color = Color3.new(args.color[1], args.color[2], args.color[3])
	end
	part.Parent = workspace
	return "pièce « " .. part.Name .. " » créée dans Workspace"
end

handlers.run_code = function(args)
	local fn, compileErr = loadstring(tostring(args.code or ""))
	if not fn then
		error("erreur de compilation : " .. tostring(compileErr))
	end
	local result = fn()
	return if result ~= nil then tostring(result) else "code exécuté"
end

handlers.insert_asset = function(args)
	local id = tonumber(args.id)
	if not id then
		error("id manquant")
	end
	-- GetObjects est autorisé en plugin et ne demande pas que le modèle soit à nous (contrairement à LoadAsset).
	local objects = game:GetObjects("rbxassetid://" .. tostring(id))
	local cam = workspace.CurrentCamera
	local target = cam.CFrame * CFrame.new(0, 0, -20)
	for _, obj: any in objects do
		obj.Parent = workspace
		if obj:IsA("Model") then
			obj:PivotTo(CFrame.new(target.Position))
		elseif obj:IsA("BasePart") then
			obj.Position = target.Position
		end
	end
	game:GetService("Selection"):Set(objects)
	local first = objects[1]
	return "modèle " .. (if first then first.Name else tostring(id)) .. " inséré"
end

local function count(roots: { Instance }, classes: { string }): number
	local n = 0
	for _, root in roots do
		for _, d in root:GetDescendants() do
			for _, c in classes do
				if d:IsA(c) then
					n += 1
					break
				end
			end
		end
	end
	return n
end

handlers.stats = function(_args)
	-- Certains services peuvent manquer selon la place : on ignore ceux qui échouent.
	local roots: { Instance } = {}
	for _, name in { "ServerScriptService", "StarterPlayer", "StarterGui", "ReplicatedStorage", "Workspace", "ServerStorage" } do
		local ok, s = pcall(game.GetService, game, name)
		if ok and s then
			table.insert(roots, s)
		end
	end
	local starterGui: any = nil
	pcall(function()
		starterGui = game:GetService("StarterGui")
	end)
	local top = {}
	for _, child in workspace:GetChildren() do
		if #top >= 40 then
			break
		end
		if not child:IsA("Camera") and not child:IsA("Terrain") then
			table.insert(top, child.Name)
		end
	end
	return HttpService:JSONEncode({
		place = game.Name,
		placeId = game.PlaceId,
		gameId = game.GameId,
		parts = count({ workspace }, { "BasePart" }),
		models = count({ workspace }, { "Model" }),
		scripts = count(roots, { "LuaSourceContainer" }),
		guis = if starterGui then count({ starterGui }, { "ScreenGui" }) else 0,
		top = top,
	})
end

local function runCommand(cmd: any)
	local handler = handlers[cmd.kind]
	local ok: boolean, message: any
	if not handler then
		ok, message = false, "type d'ordre inconnu : " .. tostring(cmd.kind)
	else
		local recording = ChangeHistoryService:TryBeginRecording("Roblox IA #" .. tostring(cmd.id))
		ok, message = pcall(handler, cmd.args or {})
		if recording then
			ChangeHistoryService:FinishRecording(
				recording,
				if ok then Enum.FinishRecordingOperation.Commit else Enum.FinishRecordingOperation.Cancel
			)
		end
	end
	pcall(function()
		HttpService:PostAsync(
			BASE_URL .. "/result",
			HttpService:JSONEncode({ id = cmd.id, ok = ok, message = tostring(message) }),
			Enum.HttpContentType.ApplicationJson
		)
	end)
end

local warned = false
task.spawn(function()
	while true do
		if enabled then
			local ok, body = pcall(function()
				return HttpService:GetAsync(BASE_URL .. "/poll?place=" .. HttpService:UrlEncode(game.Name), true)
			end)
			if ok then
				if warned then
					print("[Roblox IA] Appli connectée")
					warned = false
				end
				local decoded, cmds = pcall(HttpService.JSONDecode, HttpService, body)
				if decoded and typeof(cmds) == "table" then
					for _, cmd in cmds do
						runCommand(cmd)
					end
				end
			elseif not warned then
				warned = true
				print("[Roblox IA] Appli introuvable, je réessaie en boucle (lance roblox-ia.exe)")
			end
		end
		task.wait(POLL_DELAY)
	end
end)
