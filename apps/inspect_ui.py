"""Inspect the local Slint runtime without registering a persistent server."""
import base64
import json
import os
import pathlib
import sys
import urllib.request

port = int(os.environ.get("SLINT_MCP_PORT", 9315))
client = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def call(name, **args):
    request = urllib.request.Request(
        f"http://127.0.0.1:{port}/mcp",
        data=json.dumps(dict(jsonrpc="2.0", id=1, method="tools/call",
                             params=dict(name=name, arguments=args))).encode(),
        headers={"Content-Type": "application/json", "Accept": "application/json, text/event-stream"},
    )
    with client.open(request, timeout=15) as response:
        result = json.load(response)
    if "error" in result or result["result"].get("isError"):
        raise RuntimeError(result)
    return result["result"]["content"][0]


windows = json.loads(call("list_windows")["text"])["windowHandles"]
print(json.dumps(windows))
root = json.loads(call("get_window_properties", windowHandle=windows[0])["text"])["rootElementHandle"]
print(json.dumps(json.loads(call("get_element_tree", elementHandle=root, maxElements=30)["text"])))
shot = call("take_screenshot", windowHandle=windows[0])
with pathlib.Path(sys.argv[1]).open("xb") as output:
    output.write(base64.b64decode(shot["data"], validate=True))
