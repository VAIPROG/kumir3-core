"""Exercise the example via HTTP, either compiled or interpreted."""
from contextlib import ExitStack
import http.client
import json
import os
import socket
import subprocess
import sys
import time
import tempfile
from pathlib import Path


def check(port):
    def request(method, path, payload, code, expected):
        client = http.client.HTTPConnection("127.0.0.1", port, timeout=4)
        try:
            client.request(method, path, body=payload, headers={"Content-Type": "application/json"})
            response = client.getresponse()
            data = response.read()
            if response.status != code or json.loads(data) != expected:
                raise RuntimeError((response.status, data))
        finally:
            client.close()

    def health():
        request("GET", "/health", None, 200, {"ok": True})

    health()
    # More partial clients than the old 32-slot server could serve.
    # Complete them after health returns and verify each connection.
    with ExitStack() as stack:
        pending = []
        for _ in range(96):
            conn = stack.enter_context(socket.create_connection(("127.0.0.1", port), timeout=4))
            conn.sendall(b"GET /health HTTP/1.1\r\nHost: localhost\r\n")
            pending.append(conn)
        health()
        request("POST", "/echo", b'{"message":42}', 200, {"message":42})
        for conn in pending:
            conn.sendall(b"\r\n")
        for conn in pending:
            with http.client.HTTPResponse(conn) as response:
                response.begin()
                if response.status != 200 or json.loads(response.read()) != {"ok": True}:
                    raise RuntimeError("incomplete burst response")
    # A complete request must finish before we release the other clients.
    with socket.create_connection(("127.0.0.1", port), timeout=4) as headers, \
         socket.create_connection(("127.0.0.1", port), timeout=4) as body:
        headers.sendall(b"GET /health HTTP/1.1\r\nHost: local")
        body.sendall(b"POST /echo HTTP/1.1\r\nHost: localhost\r\nContent-Length: 15\r\n\r\n{")
        health()
        body.sendall(b'"message":"x"}')
        response = http.client.HTTPResponse(body)
        response.begin()
        if response.status != 200 or json.loads(response.read()) != {"message": "x"}:
            raise RuntimeError("delayed body was not routed to its own connection")
        headers.sendall(b"host\r\n\r\n")
        response = http.client.HTTPResponse(headers)
        response.begin()
        if response.status != 200 or json.loads(response.read()) != {"ok": True}:
            raise RuntimeError("delayed headers failed")
    for method, path in [("GET", "/other"), ("GET", "/health?test=1"), ("POST", "/health")]:
        request(method, path, None, 404, {"error": "not found"})
    for message in ["", "привет 🦀", None, [1, True, {"x": 2}], '"\n\\']:
        obj = {"message": message}
        request("POST", "/echo", json.dumps(obj).encode(), 200, obj)
    for bad in [b'{"message":1}garbage', b'{}', b'[']:
        request("POST", "/echo", bad, 400, {"error": "expected message"})

    for header, status in [(b"Content-Length: 1048577", 413),
                           (b"Content-Length: 0\r\nContent-Length: 2", 400),
                           (b"Transfer-Encoding: chunked", 400)]:
        with socket.create_connection(("127.0.0.1", port), timeout=4) as sock:
            sock.sendall(b"POST /echo HTTP/1.1\r\nHost: localhost\r\n" + header + b"\r\n\r\n")
            response = http.client.HTTPResponse(sock)
            response.begin()
            if response.status != status:
                raise RuntimeError(response.status)

    body = '{"message":"ёж"}'.encode()
    with socket.create_connection(("127.0.0.1", port), timeout=4) as sock:
        sock.sendall(b"POST /echo HTTP/1.1\r\nHost: localhost\r\nContent-Len")
        time.sleep(0.02)
        sock.sendall(b"gth: %d\r\n\r\n" % len(body) + body[:-3])
        time.sleep(0.02)
        sock.sendall(body[-3:])
        response = http.client.HTTPResponse(sock)
        response.begin()
        if response.status != 200 or json.loads(response.read()) != {"message": "ёж"}:
            raise RuntimeError("fragmented request failed")
    for _ in range(270):
        health()


def exercise(command):
    with tempfile.TemporaryDirectory() as tmp:
        storage = Path(tmp) / "progress.json"
        for restart in (False, True):
            serve(command, storage, restart)


def serve(command, storage, restart):
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    env = dict(os.environ, KUMIR_BIND=f"127.0.0.1:{port}")
    env["KUMIR_DATA"] = str(storage)
    env["KUMIR_WEB"] = str(Path(__file__).resolve().parents[1] / "examples/backend/index.html")
    process = subprocess.Popen(command, env=env)
    try:
        for _ in range(100):
            if process.poll() is not None:
                raise RuntimeError(f"server exited with {process.returncode}")
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=1):
                    break
            except (ConnectionRefusedError, TimeoutError):
                time.sleep(0.05)
        expected = dict(backend=True, api=True, web=False, mobile=False)

        def progress(method, payload=None, status=200):
            client = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
            try:
                client.request(method, "/api/progress", body=payload)
                response = client.getresponse()
                value = json.loads(response.read())
                if response.status != status:
                    raise RuntimeError((response.status, value))
                return value
            finally:
                client.close()

        if restart:
            if progress("GET") != expected:
                raise RuntimeError("state lost after server restart")
            return
        if progress("GET") != dict.fromkeys(expected, False):
            raise RuntimeError("incorrect initial state")
        if progress("PUT", json.dumps(expected)) != expected:
            raise RuntimeError("write failed")
        progress("PUT", b'{"backend":123}', 400)
        if progress("GET") != expected:
            raise RuntimeError("invalid update changed state")
        check(port)
        print("HTTP checks passed", command)
    finally:
        if process.poll() is None:
            process.kill()
        process.wait(timeout=5)


if __name__ == "__main__":
    exercise(sys.argv[1:])
