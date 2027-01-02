//! A scripted agent that behaves like codex-acp 2.18: threads live in a file
//! that every process shares, a thread exists once it has a real turn, and
//! `_session/read` refuses a session the same process holds.

pub(super) const MOCK_AGENT: &str = r#"
import json, os, sys, uuid

root, mode = sys.argv[1], sys.argv[2]
store = os.path.join(root, "threads.json")
open_now, eph = set(), set()
cursors = False

def load():
    try:
        with open(store) as f: return json.load(f)
    except FileNotFoundError: return {}

def save(db):
    with open(store, "w") as f: json.dump(db, f)

def send(o): print(json.dumps(dict(o, jsonrpc="2.0")), flush=True)
def update(sid, u): send({"method": "session/update", "params": {"sessionId": sid, "update": u}})
def chunk(sid, kind, mid, text):
    u = {"sessionUpdate": kind, "content": {"type": "text", "text": text}}
    if mid: u["messageId"] = mid
    update(sid, u)

OPTIONS = {"configOptions": [{"id": "model", "name": "Model", "category": "model", "type": "select",
    "currentValue": "m1", "options": [{"value": "m1", "name": "Model One"}]}]}

class Refuse(Exception):
    def __init__(self, code, message, data=None): self.e = {"code": code, "message": message, "data": data}

def replay(sid, turns):
    if mode == "empty": return
    update(sid, {"sessionUpdate": "session_info_update", "title": "Agent title"})
    for i, t in enumerate(turns):
        chunk(sid, "user_message_chunk", "u" + t["id"], t["prompt"])
        if cursors and i > 0:
            update(sid, {"sessionUpdate": "cursor_update", "cursorId": "before:" + t["id"],
                "capabilities": {"fork": {}},
                "anchor": {"type": "user_message", "messageId": "u" + t["id"], "position": "before"}})
        chunk(sid, "agent_message_chunk", "a" + t["id"], t["reply"])

def handle(method, p):
    global cursors
    sid, db = p.get("sessionId"), load()
    if method == "initialize":
        cursors = "cursors" in p["clientCapabilities"].get("session", {})
        caps = {"close": {}, "resume": {}, "list": {}, "delete": {}, "fork": {}, "options": {},
                "systemPrompt": {}, "_meta": {"ephemeral": {}}}
        r = {"protocolVersion": 1, "agentCapabilities": {"loadSession": True, "sessionCapabilities": caps},
             "authMethods": [], "_meta": {"sessionRead": {"supported": True}}}
        if mode == "old":
            r["_meta"] = {}
            del caps["_meta"], caps["fork"]
        return r
    if method == "session/new":
        sid = "s-" + uuid.uuid4().hex[:8]
        open_now.add(sid)
        if (p.get("_meta") or {}).get("codex", {}).get("ephemeral"): eph.add(sid)
        return dict(OPTIONS, sessionId=sid)
    if method == "session/prompt":
        text = p["prompt"][0]["text"]
        if text.startswith("/"):
            chunk(sid, "agent_message_chunk", None, "local answer")
            return {"stopReason": "end_turn"}
        t = {"id": uuid.uuid4().hex[:8], "prompt": text, "reply": "re: " + text}
        if sid not in eph:
            db.setdefault(sid, []).append(t); save(db)
        chunk(sid, "agent_message_chunk", "a" + t["id"], t["reply"])
        if cursors:
            update(sid, {"sessionUpdate": "cursor_update", "cursorId": "after:" + t["id"],
                "capabilities": {"fork": {}},
                "anchor": {"type": "agent_message", "messageId": "a" + t["id"], "position": "after"}})
        return {"stopReason": "end_turn"}
    if method in ("session/close",):
        open_now.discard(sid); return {}
    if method == "session/delete":
        db.pop(sid, None); save(db); return {}
    if sid not in db: raise Refuse(-32002, "Session not found: " + sid, {"sessionId": sid})
    if method == "_session/read":
        if sid in open_now: raise Refuse(-32600, "open", {"reason": "session_already_open"})
        replay(sid, db[sid]); return {}
    if method == "session/options": return OPTIONS
    if method in ("session/resume", "session/load"):
        busy = os.path.join(root, "busy")
        if os.path.exists(busy):
            n = int(open(busy).read())
            if n > 0:
                open(busy, "w").write(str(n - 1))
                raise Refuse(-32600, "Invalid request: in use", {"reason": "thread_active_writer"})
        if mode == "mismatch":
            raise Refuse(-32600, "Invalid request: other provider", {"reason": "model_provider_mismatch"})
        if method == "session/load": replay(sid, db[sid])
        open_now.add(sid); return OPTIONS
    if method == "session/fork":
        turns = db[sid]
        if p.get("cursorId"):
            ids = ["before:" + t["id"] for t in turns]
            turns = turns[:ids.index(p["cursorId"])]
        new = "f-" + uuid.uuid4().hex[:8]
        db[new] = turns; save(db); open_now.add(new)
        return dict(OPTIONS, sessionId=new)
    return {}

for line in sys.stdin:
    msg = json.loads(line)
    method, rid, p = msg.get("method"), msg.get("id"), msg.get("params") or {}
    if rid is None or method is None: continue
    with open(os.path.join(root, "log.jsonl"), "a") as f:
        f.write(json.dumps({"pid": os.getpid(), "method": method, "params": p}) + "\n")
    try: send({"id": rid, "result": handle(method, p)})
    except Refuse as r: send({"id": rid, "error": r.e})
"#;
