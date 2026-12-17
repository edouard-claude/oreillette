"""One real hour, one stdio client. Only synthetic demo data, never the microphone."""
import json
import os
import select
import subprocess
import time
from pathlib import Path

bin_path = Path("target/Oreillette.app/Contents/MacOS/oreillette").resolve()
env = dict(os.environ, OREILLETTE_DEMO_HOUR="1")
for key in list(env):
    if key.startswith("OREILLETTE_COACH"):
        del env[key]
process = subprocess.Popen([bin_path, "demo-mcp"], env=env, text=True,
                           stdin=subprocess.PIPE, stdout=subprocess.PIPE)
sequence = 0


def send(method, params, notify=False):
    global sequence
    request = dict(jsonrpc="2.0", method=method, params=params)
    if not notify:
        sequence += 1
        request["id"] = sequence
    print(json.dumps(request), file=process.stdin, flush=True)
    if notify:
        return
    if not select.select([process.stdout], [], [], 20)[0]:
        raise TimeoutError(method)
    response = json.loads(process.stdout.readline())
    assert response["id"] == sequence
    return response["result"]


def call(name, **args):
    r = send("tools/call", dict(name=name, arguments=args))
    assert not r["isError"], r
    return json.loads(r["content"][0]["text"])


session = None
try:
    send("initialize", dict(protocolVersion="2025-11-25", capabilities={},
                            clientInfo=dict(name="hour-test", version="1")))
    send("notifications/initialized", {}, True)
    assert call("status")["state"] == "stopped"
    result = call("start", title="HourTest", consent_confirmed=True, coach="client", brief="Budget")
    session = result["session_id"]
    started = previous = time.monotonic()
    cursor = waits = empty = hints = 0
    gap = 0
    report = 0
    while True:
        now = time.monotonic()
        gap = max(gap, now - previous)
        previous = now
        if now - started >= report or result.get("state") == "stopped":
            print(json.dumps(dict(seconds=round(now-started, 2), pid=process.pid,
                                  waits=waits, empty=empty, cursor=cursor, hints=hints,
                                  max_gap_s=round(gap, 2), state=result.get("state"))), flush=True)
            report += 60
        if result.get("state") == "stopped":
            assert "next" not in result
            break
        follow = result["next"]
        assert follow["tool"] == "wait_next"
        assert follow["arguments"] == dict(session_id=session, cursor=cursor, timeout_s=5)
        result = call(follow["tool"], **follow["arguments"])
        waits += 1
        if not result["segments"]:
            empty += 1
        for segment in result["segments"]:
            cursor += 1
            assert segment["id"] == cursor
        assert result["cursor"] == cursor
        if cursor in (1, 181, 358) and result["segments"] and result["state"]=="recording":
            result = call("show_hint", session_id=session, cursor=cursor, text="Qui valide le budget ?")
            assert result["accepted"]
            hints += 1
    assert 3599 <= now-started <= 3615 and gap < 12 and cursor == 360 and hints == 3
    assert call("stop", session_id=session)["count"] == cursor
    session = None
    print("PASS", flush=True)
finally:
    if session and process.poll() is None:
        call("stop", session_id=session)
    process.stdin.close()
    process.wait(timeout=10)
