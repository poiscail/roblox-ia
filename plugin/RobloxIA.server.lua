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
-- Jeton secret écrit par l'appli à l'installation : sans lui, le serveur local refuse tout.
local HEADERS = { ["X-RobloxIA-Token"] = "__ROBLOXIA_TOKEN__" }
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

-- Insère un objet du Creator Store devant la caméra et le sélectionne.
handlers.insert_asset = function(args)
	local id = tonumber(args.id)
	if not id then
		error("ID d'objet invalide")
	end
	local objects = game:GetObjects("rbxassetid://" .. id)
	local camera = workspace.CurrentCamera
	local spot = if camera then camera.CFrame.Position + camera.CFrame.LookVector * 30 else Vector3.new(0, 5, 0)
	local names = {}
	for _, obj in objects do
		obj.Parent = workspace
		if obj:IsA("PVInstance") then
			obj:PivotTo(CFrame.new(spot))
		end
		table.insert(names, obj.Name)
	end
	game:GetService("Selection"):Set(objects)
	return "inséré : " .. table.concat(names, ", ")
end

-- Où en est la place : nombre de pièces, scripts et interfaces.
handlers.stats = function(_args)
	local function count(root: Instance, class: string): number
		local n = 0
		for _, d in root:GetDescendants() do
			if d:IsA(class) then
				n += 1
			end
		end
		return n
	end
	local scripts = 0
	for _, name in { "Workspace", "ServerScriptService", "StarterGui", "StarterPlayer", "ReplicatedStorage", "ServerStorage" } do
		scripts += count(game:GetService(name), "LuaSourceContainer")
	end
	return HttpService:JSONEncode({
		place = game.Name,
		placeId = game.PlaceId,
		gameId = game.GameId,
		parts = count(workspace, "BasePart"),
		scripts = scripts,
		guis = count(game:GetService("StarterGui"), "ScreenGui"),
	})
end

handlers.run_code = function(args)
	local fn, compileErr = loadstring(tostring(args.code or ""))
	if not fn then
		error("erreur de compilation : " .. tostring(compileErr))
	end
	local result = fn()
	return if result ~= nil then tostring(result) else "code exécuté"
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
			Enum.HttpContentType.ApplicationJson,
			false,
			HEADERS
		)
	end)
end

local warned = false
task.spawn(function()
	while true do
		if enabled then
			local ok, body = pcall(function()
				return HttpService:GetAsync(BASE_URL .. "/poll?place=" .. HttpService:UrlEncode(game.Name), true, HEADERS)
			end)
			if ok then
				if warned then
					print("[Roblox IA] Appli connectée")
					warned = false
				end
				local decoded, cmds = pcall(HttpService.JSONDecode, HttpService, body)
				if decoded and typeof(cmds) == "table" then
					for _, cmd in cmds do
						-- Chaque ordre dans sa propre tâche : un code qui attend ne bloque plus la connexion.
						task.spawn(runCommand, cmd)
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
