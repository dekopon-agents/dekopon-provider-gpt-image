"""Replay the studio's two cassettes through a temporary broker (Unix, Python 3.11+)."""

import base64
import json
import os
import shutil
import socket
import subprocess
import tempfile
import time
from contextlib import ExitStack, chdir
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from threading import Thread

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
FIXTURES = ROOT / "tests/fixtures"
CASES = {
    op: json.loads((ROOT / f"tests/cassettes/gpt-image/{op}.json").read_text())
    for op in ("generate", "edit")
}


def assemble():
    Path("assets").mkdir()
    shutil.copyfile(ROOT / "gpt-image-provider.wasm", "gpt-image-provider.wasm")
    for name in ("broker.yaml", "gatewayd.yaml", "dekopon.yaml", "policies.cedar",
                 "secret-map.yaml.example"):
        text = (HERE / name).read_text().replace("/home/you/studio", str(Path.cwd()))
        Path(name.removesuffix(".example")).write_text(text.replace(": 501", f": {os.getuid()}"))

    # Unsigned, synthetic account claim. No login or refresh.
    claim = {"https://api.openai.com/auth": {"chatgpt_account_id": "studio-fixture"}}
    payload = base64.urlsafe_b64encode(json.dumps(claim).encode()).decode().rstrip("=")
    Path("chatgpt.json").write_text(json.dumps({
        "version": 1, "accountId": "studio-fixture", "expiresAt": 4102444800000,
        "access": f"fixture.{payload}.unsigned", "refresh": "unused-fixture",
    }))
    subprocess.run(["dekopon-brokerd", "check", "broker.yaml", "--materialized"], check=True)
    subprocess.run(["dekopon-gatewayd", "check", "gatewayd.yaml"], check=True)


class Images(BaseHTTPRequestHandler):
    def do_POST(self):
        self.server.posts.append(self.path)
        length = int(self.headers["Content-Length"])
        for case in CASES.values():
            request = case["request"]
            expected = request["body"]["text"].encode()
            if (self.path == "/backend-api/codex" + request["path"]
                    and length == len(expected) and self.rfile.read(length) == expected
                    and self.headers.get("Authorization", "").startswith("Bearer fixture.")
                    and self.headers.get("ChatGPT-Account-Id") == "studio-fixture"):
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(json.dumps(case["response"]["body"]["json"]).encode())
                return
        self.send_error(400, "Unexpected path, body or subscription headers")


def exchange(request, fds=()):
    """Stand in for the gateway. The broker carries asset and stdout handles over Unix sockets."""
    request["attestation"] = {
        "agent": "chat-image-studio", "subjects": ["drn:slack:user:t0123abcd:u0123abcd"],
        "invocation": request.get("invocation"),
        "scope": {
            "kind": "slack", "transport": "workspace-slack", "trigger": "message",
            "conversation": {"kind": "directMessage", "container": "t0123abcd", "id": "d0123abcd"},
        },
    }
    data = json.dumps({"apiVersion": "dekopon.dev/broker/v1alpha2", "request": request}).encode()
    with socket.socket(socket.AF_UNIX) as client:
        client.settimeout(30)
        client.connect("broker.sock")
        frame = len(data).to_bytes(4, "big") + data
        sent = socket.send_fds(client, [frame], fds) if fds else 0
        if sent < len(frame):
            client.sendall(frame[sent:])
        prefix, attached, _, _ = socket.recv_fds(client, 4, 5)
        with client.makefile("rb") as stream:
            prefix += stream.read(4 - len(prefix))
            response = json.loads(stream.read(int.from_bytes(prefix, "big")))["response"]
        return response, attached


def run(server, op, allowed):
    argv = [{"text": op}, {"text": "--prompt"}, {"text": "a synthetic orange square"}]
    rows = []
    inputs = ("synthetic-image.png", "synthetic-reference-2.png") if op == "edit" else ()
    server.posts.clear()
    with ExitStack() as stack:
        fds = []
        for i, name in enumerate(inputs):
            path = FIXTURES / name
            fds.append(stack.enter_context(path.open("rb")).fileno())
            rows.append(dict(id=i + 1, contentType="image/png", encoding="identity",
                             bytes=path.stat().st_size, origin="chat", sent=False))
            argv.extend([{"text": "--image"}, {"asset": i}])
        reader, writer = socket.socketpair()
        with reader, writer:
            response, attached = exchange(dict(
                operation="run", word="image", argv=argv, assets=rows, sendsRemaining=1,
                invocation=f"studio-{op}", streams={"stdin": False},
                traceParent="00-11111111111111111111111111111111-2222222222222222-01",
            ), fds + [writer.fileno()])
        files = [stack.enter_context(os.fdopen(fd, "rb")) for fd in attached]
        assert response["type"] == "ran", response
        outcome = response["outcome"]
        if not allowed:
            assert outcome["type"] == "rendered" and outcome["status"] == 127, outcome
            assert "gpt-image.edit isn't granted" in outcome["stderr"], outcome
            assert not files and not server.posts, server.posts
            print("image edit refused before HTTP (0 POSTs, 0 attachments)")
            return

        assert outcome["type"] == "invoked" and outcome["result"]["outcome"] == "Succeeded", outcome
        assert server.posts == ["/backend-api/codex" + CASES[op]["request"]["path"]], server.posts
        assert len(files) == len(outcome["attached"]) == 1 and not outcome["sent"], outcome
        image = outcome["attached"][0]
        assert image["contentType"] == "image/png" and image["encoding"] == "base64", image
        png = base64.b64decode(files[0].read(1024), validate=True)
        assert png == (FIXTURES / "synthetic-output.png").read_bytes(), "Unexpected PNG"
        print(f"image {op} allowed (1 POST, 1 PNG attached, 0 sent)")


def loopback(server):
    # Keep both exact paths and all budgets. Allow plaintext only in the temporary copy.
    authority = f"127.0.0.1:{server.server_port}"
    for path in (Path("broker.yaml"), Path("secret-map.yaml")):
        path.write_text(path.read_text().replace("chatgpt.com", authority).replace(
            "allowPlaintextLoopback: false", "allowPlaintextLoopback: true"))
    with open("broker.yaml", "a") as broker:
        broker.write(f"\nproviderSettings:\n  gpt-image:\n"
                     f"    baseUrl: http://{authority}/backend-api/codex\n")
    server.posts = []
    Thread(target=server.serve_forever, daemon=True).start()


def exercise(server, allow_edit):
    with subprocess.Popen(["dekopon-brokerd", "--config", "broker.yaml"],
                          env={**os.environ, "RUST_LOG": "warn"}) as process:
        try:
            for _ in range(300):
                if process.poll() is not None:
                    raise RuntimeError("Broker failed to start")
                if Path("broker.sock").exists():
                    break
                time.sleep(0.1)
            else:
                raise TimeoutError("Broker socket did not appear within 30 seconds")
            surface, _ = exchange({"operation": "capabilities"})
            assert surface["type"] == "capabilities", surface
            granted = {row["capability"]["id"] for row in surface["capabilities"]}
            expected = {"gpt-image.generate"}
            if allow_edit:
                expected.add("gpt-image.edit")
            assert granted == expected, granted
            print("Granted", sorted(granted), "(asset.send unavailable)")
            run(server, "generate", True)
            run(server, "edit", allow_edit)
        finally:
            process.terminate()


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without Python optimization to enable the replay assertions")
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as directory, chdir(directory):
        assemble()
        with HTTPServer(("127.0.0.1", 0), Images) as server:
            loopback(server)
            try:
                exercise(server, allow_edit=True)
                policy = Path("policies.cedar")
                before, edit = policy.read_text().split('@id("chat-image-studio-edit-for-artist")')
                policy.write_text(before + edit.split(";", 1)[1])
                exercise(server, allow_edit=False)
            finally:
                server.shutdown()
