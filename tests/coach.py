"""Exercise the signed demo app, with no microphone, MCP reader or real model."""
import json
import os
import subprocess
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer

BIN = "target/Oreillette.app/Contents/MacOS/oreillette"


class Fixture(BaseHTTPRequestHandler):
    def do_POST(self):
        assert self.path == "/v1/chat/completions"
        req = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert req["model"] == "fixture"
        context = json.loads(req["messages"][1]["content"])
        reply = {"action": "silence"}
        if context["recent"]:
            assert context["brief"] == "Budget"
            if context["recent"][-1]["id"] == 2 and context["refocus_allowed"]:
                reply = dict(action="hint", kind="refocus", text="Qui valide le budget ?",
                             topic_id="q1", evidence_ids=[1, 2])
        self.send_response(200)
        self.end_headers()
        self.wfile.write(json.dumps({"choices": [{"message": {"content": json.dumps(reply)}}]}).encode())


def call(name, **args):
    request = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=name, arguments=args))
    response = subprocess.check_output([BIN, "demo-mcp"], input=json.dumps(request)+"\n",
                                       text=True, timeout=15, env=env)
    return json.loads(json.loads(response)["result"]["content"][0]["text"])


with HTTPServer(("127.0.0.1", 0), Fixture) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    env = dict(os.environ, OREILLETTE_COACH_MODEL="fixture",
               OREILLETTE_COACH_URL=f"http://127.0.0.1:{server.server_port}/v1/chat/completions")
    assert call("status")["state"] == "stopped"
    args = dict(title="CoachDemo", consent_confirmed=True, coach="local", brief="Budget")
    session = call("start", **args)["session_id"]
    try:
        time.sleep(15.8)
        state = call("status")
        print(state["coach"], flush=True)
        assert state["cursor"] == 0
        assert state["coach"]["visible"] and state["coach"]["displays"] == 1
        assert call("start", **dict(args, brief="Autre"))["session_id"] == session
        time.sleep(1.6)
        after = call("status")
        assert not after["coach"]["visible"] and after["elapsed_s"] < 19
        assert after["coach"]["displays"] == 1
    finally:
        assert call("stop", session_id=session)["count"] == 3
    assert call("stop", session_id=session)["count"] == 3
    assert call("status")["state"] == "stopped"

# No provider, no remote voice. A new process must start idle after auto-stop.
env.update(OREILLETTE_COACH_FIRST_S="2", OREILLETTE_COACH_GRACE_S="1",
           OREILLETTE_COACH_FINISH_S="2", OREILLETTE_COACH_MODEL="")
session = call("start", **args)["session_id"]
time.sleep(0.4)
assert call("status")["coach"]["state"] == "unavailable"
time.sleep(3)
assert call("status")["state"] == "paused"
time.sleep(2)
assert call("status")["state"] == "stopped"
assert call("read", session_id=session, from_cursor=0)["cursor"] == 1
