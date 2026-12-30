#!/usr/bin/env python3
"""Check an installed acdc-lsp directly over stdio, without Zed."""
import json
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import time


def check(binary: Path) -> None:
    with tempfile.TemporaryDirectory(prefix="acdc-lsp-smoke-") as directory:
        root = Path(directory)
        file = root / "fixture.adoc"
        bad = "= Fixture\n\nSee xref:missing[].\n"
        fixed = bad + "\n[[missing]]\n== Target\n\nA target.\n"
        file.write_text(bad, encoding="utf-8")
        uri = file.as_uri()
        with (root / "server.log").open("w+b") as stderr:
            process = subprocess.Popen(
                [str(binary)], cwd=root, stdin=subprocess.PIPE,
                stdout=subprocess.PIPE, stderr=stderr,
            )
            messages = queue.Queue()

            def read_messages():
                try:
                    while True:
                        headers = {}
                        while True:
                            line = process.stdout.readline()
                            if not line:
                                raise EOFError("server stdout closed")
                            if line in (b"\r\n", b"\n"):
                                break
                            key, value = line.decode("ascii").split(":", 1)
                            headers[key.lower()] = value.strip()
                        size = int(headers["content-length"])
                        messages.put(json.loads(process.stdout.read(size)))
                except Exception as error:
                    messages.put(error)

            threading.Thread(target=read_messages, daemon=True).start()

            def send(message):
                packet = json.dumps({"jsonrpc": "2.0", **message}).encode()
                process.stdin.write(f"Content-Length: {len(packet)}\r\n\r\n".encode() + packet)
                process.stdin.flush()

            def until(predicate):
                deadline = time.monotonic() + 15
                while time.monotonic() < deadline:
                    item = messages.get(timeout=max(0.01, deadline - time.monotonic()))
                    if isinstance(item, Exception):
                        raise item
                    if predicate(item):
                        return item
                    if "id" in item and "method" in item:
                        # Respond to optional server requests without adding client capabilities.
                        send({"id": item["id"], "error": {"code": -32601, "message": "Unsupported"}})
                raise TimeoutError("Expected LSP message did not arrive")

            def diagnostics(message):
                return (
                    message.get("method") == "textDocument/publishDiagnostics"
                    and message["params"]["uri"] == uri
                )

            try:
                send({"id": 1, "method": "initialize", "params": {
                    "processId": None, "rootUri": root.as_uri(),
                    "capabilities": {}, "workspaceFolders": None,
                }})
                response = until(lambda m: m.get("id") == 1 and "method" not in m)
                assert "result" in response, response
                server = response["result"].get("serverInfo", {})
                print("initialize:", server)
                send({"method": "initialized", "params": {}})
                send({"method": "textDocument/didOpen", "params": {"textDocument": {
                    "uri": uri, "languageId": "asciidoc", "version": 1, "text": bad,
                }}})
                warning = until(lambda m: diagnostics(m) and any(
                    "missing" in d["message"] for d in m["params"]["diagnostics"]))
                print("didOpen:", [d["message"] for d in warning["params"]["diagnostics"]])
                send({"method": "textDocument/didChange", "params": {
                    "textDocument": {"uri": uri, "version": 2},
                    "contentChanges": [{"text": fixed}],
                }})
                result = until(lambda m: diagnostics(m) and not m["params"]["diagnostics"])
                print("didChange:", result["params"]["diagnostics"])
                assert file.read_text(encoding="utf-8") == bad
                send({"id": 2, "method": "shutdown", "params": None})
                until(lambda m: m.get("id") == 2 and "method" not in m)
                send({"method": "exit"})
                assert process.wait(timeout=10) == 0
            except Exception:
                stderr.seek(0)
                print(stderr.read().decode(errors="replace"), file=sys.stderr)
                raise
            finally:
                if process.poll() is None:
                    process.kill()
                    process.wait()


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("Usage: python3 scripts/check-server.py /absolute/path/to/acdc-lsp")
    check(Path(sys.argv[1]).resolve(strict=True))
