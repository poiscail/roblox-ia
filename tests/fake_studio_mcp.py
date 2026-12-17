"""Faux serveur MCP de Roblox Studio pour les tests (stdio, JSON-RPC une ligne par message).
Mêmes noms d'outils que le serveur intégré à Studio. Le premier playtest affiche une erreur
de script dans la console ; les suivants sont propres. screen_capture renvoie l'image « PNG ». Un code contenant CRASH échoue."""
import base64
import json
import sys

STUDIO = "studio-1"
plays = 0
console = ["Studio prêt"]


def tool(name, props, required=()):
    return {"name": name, "description": name,
            "inputSchema": {"type": "object", "properties": props, "required": list(required)}}


TOOLS = [
    tool("list_roblox_studios", {}),
    tool("execute_luau", {"studio_id": {"type": "string"}, "code": {"type": "string"},
                          "datamodel_type": {"type": "string", "enum": ["Edit", "Client", "Server"]}},
         ["studio_id", "code", "datamodel_type"]),
    tool("start_stop_play", {"studio_id": {"type": "string"},
                             "mode": {"type": "string", "enum": ["start_play", "stop", "run_server"]}}),
    tool("get_console_output", {"studio_id": {"type": "string"}}),
    tool("screen_capture", {"studio_id": {"type": "string"}}),
    tool("insert_asset", {"studio_id": {"type": "string"}, "asset_id": {"type": "integer"}}),
]


def text(t, error=False):
    return {"content": [{"type": "text", "text": t}], "isError": error}


def call(name, a):
    global plays
    if name == "list_roblox_studios":
        return text(json.dumps({"studios": [{"name": "Baseplate", "studio_id": STUDIO}]}))
    if a.get("studio_id") != STUDIO:
        return text("studio_id manquant", True)
    if name == "execute_luau":
        # Réponses bizarres de Studio, pour les tests.
        if "VIDE" in a["code"]:
            return {"content": []}
        if "IMAGE" in a["code"]:
            return {"content": [{"type": "image", "data": "", "mimeType": "image/png"}]}
        if "CASSE" in a["code"]:
            return {"pas_de_content": 1}
        if "QUITTE" in a["code"]:
            sys.exit(0)
        if "CRASH" in a["code"]:
            return text("Script:1: attempt to call a nil value", True)
        return text(f"exécuté en {a['datamodel_type']} sur {STUDIO} : {a['code'][:40]}")
    if name == "start_stop_play":
        if a["mode"] == "start_play":
            plays += 1
            console.append("Partie lancée")
            if plays == 1:
                console.append("ServerScriptService.Score_IA:12: attempt to index nil with 'leaderstats'")
        return text("ok")
    if name == "screen_capture":
        return {"content": [{"type": "image", "data": base64.b64encode(b"PNG").decode(), "mimeType": "image/png"}]}
    if name == "insert_asset":
        return text(f"modèle {a['asset_id']} inséré")
    if name == "get_console_output":
        return text("\n".join(console))
    return text("outil inconnu", True)


for line in sys.stdin:
    if not line.strip():
        continue
    msg = json.loads(line)
    if "id" not in msg:
        continue  # notification
    m = msg.get("method")
    if m == "initialize":
        result = {"protocolVersion": msg["params"].get("protocolVersion", "2025-06-18"),
                  "capabilities": {"tools": {}}, "serverInfo": {"name": "faux-studio", "version": "1"}}
    elif m == "tools/list":
        result = {"tools": TOOLS}
    elif m == "tools/call":
        result = call(msg["params"]["name"], msg["params"].get("arguments") or {})
    else:
        result = {}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": msg["id"], "result": result}) + "\n")
    sys.stdout.flush()
