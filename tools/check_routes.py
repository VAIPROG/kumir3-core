"""Run the same HTTP route contract against CLI and standalone builds."""
from concurrent.futures import ThreadPoolExecutor
import http.client
import json
import os
import socket
import subprocess
import sys
import time


def persistent(port):
    # HTTPConnection can reconnect silently. Verify the identity of the socket.
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    conn.connect()
    original = conn.sock
    try:
        for i in range(100):
            method, data, headers, expected = "GET", "", {}, "light"
            if i == 0:
                method, data, expected = "PUT", "dark", "dark"
            elif i == 1:
                headers["Cookie"] = "other=1; theme=dark; theme=light"
                expected = "dark"
            elif i == 2:
                method = "DELETE"
            elif i == 3:
                headers["Cookie"] = "Theme=light; theme=x=y"
                expected = "x=y"
            conn.request(method, "/theme", body=data, headers=headers)
            response = conn.getresponse()
            cookie = response.getheader("Set-Cookie")
            result = response.read()
            if response.status != 200 or result != expected.encode():
                raise RuntimeError((i, response.status, result))
            prefix = {0: "theme=dark", 2: "theme=; Max-Age=0"}.get(i)
            if cookie != (prefix + "; Path=/; Secure; HttpOnly; SameSite=Lax" if prefix else None):
                raise RuntimeError((i, cookie))
            if i < 99 and conn.sock is not original:
                raise RuntimeError(f"connection changed at {i}")
            if i == 99 and not response.will_close:
                raise RuntimeError("connection limit ignored")
    finally:
        conn.close()

    def exchange(raw):
        with socket.create_connection(("127.0.0.1", port), timeout=5) as sock:
            sock.sendall(raw)
            with sock.makefile("rb") as stream:
                return stream.read()

    # A single read may contain several requests, even across a UTF-8 body.
    result = exchange(
        b"POST /echo HTTP/1.1\r\nHost: localhost\r\nContent-Length: 4\r\n\r\n"
        + "ёж".encode()
        + b"HEAD /theme HTTP/1.1\r\nHost: localhost\r\n\r\n"
        + b"GET /theme HTTP/1.1\r\nHost: localhost\r\nConnection: keep-alive, ClOsE\r\n\r\n"
    )
    if (result.count(b"HTTP/1.1 200 ") != 3 or result.count(b"Connection: keep-alive") != 2
            or b"\r\n\r\n" + "ёж".encode() + b"HTTP/1.1" not in result
            or result.count(b"light") != 1 or not result.endswith(b"\r\n\r\nlight")):
        raise RuntimeError(result[:512])
    for first, code in [
        (b"GET /theme HTTP/1.0", 200),
        (b"POST /echo HTTP/1.1\r\nHost: localhost\r\nContent-Length: bad", 400),
    ]:
        result = exchange(first + b"\r\n\r\nGET /theme HTTP/1.0\r\n\r\n")
        if result.count(b"HTTP/1.1 ") != 1 or not result.startswith(f"HTTP/1.1 {code} ".encode()):
            raise RuntimeError(result[:512])


def cors_openapi(port, enabled):
    origin = "https://app.example"
    other = "https://app.example.evil.invalid"

    def send(method, path, status, source=origin, **extra):
        connection = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
        try:
            headers = {"Origin": source, **extra}
            connection.request(method, path, headers=headers)
            response = connection.getresponse()
            data = response.read()
            if response.status != status:
                raise RuntimeError((method, path, status, response.status, data[:128]))
            allow = response.getheader("Access-Control-Allow-Origin")
            expected = source if enabled and source == origin and status != 403 else None
            if allow != expected:
                raise RuntimeError((path, headers, response.getheaders()))
            if expected and (response.getheader("Access-Control-Allow-Credentials") != "true"
                             or "Origin" not in response.getheader("Vary", "")):
                raise RuntimeError(response.getheaders())
            return data, response
        finally:
            connection.close()

    preflight = {"Access-Control-Request-Method": "POST",
                 "Access-Control-Request-Headers": "content-type, X-Request-ID"}
    if not enabled:
        send("GET", "/openapi.json", 404)
        send("OPTIONS", "/users", 204, **preflight)
        return
    _, options = send("OPTIONS", "/users", 204, **preflight)
    if (options.getheader("Access-Control-Allow-Methods") != "OPTIONS, POST"
            or options.getheader("Access-Control-Allow-Headers") != "content-type, x-request-id"
            or "Access-Control-Request-Headers" not in options.getheader("Vary", "")):
        raise RuntimeError(options.getheaders())
    send("OPTIONS", "/users", 403, other, **preflight)
    send("OPTIONS", "/users", 403, **{"Access-Control-Request-Method": "DELETE"})
    send("OPTIONS", "/users", 403, **{**preflight, "Access-Control-Request-Headers": "X-No"})
    send("OPTIONS", "/notes/1", 204, **{"Access-Control-Request-Method": "PATCH"})
    data, reply = send("GET", "/hello/team?check=1", 200)
    if data != b"Kumir 3" or reply.getheader("Content-Length") != "7":
        raise RuntimeError("wrong literal route response")
    send("GET", "/hello/team", 200, other)
    send("GET", "/hello/team", 200, "null")
    send("GET", "/missing", 404)
    send("GET", "/users", 405)
    send("GET", "/lookup", 400)
    data, response = send("GET", "/openapi.json", 200)
    spec = json.loads(data)
    paths = spec["paths"]
    users = paths["/users"]["post"]
    path = paths["/notes/{номер}"]
    if (response.getheader("Content-Type") != "application/json"
            or spec["openapi"] != "3.1.0" or spec["info"] != {"title": "PROD", "version": "v2"}
            or path["parameters"][0]["name"] != "номер" or not path["parameters"][0]["required"]
            or set(path) != {"parameters", "put", "patch", "delete"}
            or "application/json" not in users["requestBody"]["content"]
            or "application/json" not in users["responses"]["201"]["content"]
            or "/user/name" not in users["requestBody"]["description"]
            or set(users["responses"]["201"]["content"]["application/json"]["schema"]["properties"]) != {"city", "name"}
            or "X-Request-Id" not in users["responses"]["201"]["headers"]
            or not {"201", "422", "400"}.issubset(users["responses"])
            or {(p["in"], p["name"]) for p in users["parameters"]}
               != {("query", "city"), ("header", "X-Request-Id")}
            or paths["/theme"]["get"]["parameters"][0]["in"] != "cookie"
            or "/openapi.json" in paths):
        raise RuntimeError("Incorrect OpenAPI contract")
    body, head = send("HEAD", "/openapi.json", 200)
    if body or int(head.getheader("Content-Length")) != len(data):
        raise RuntimeError("invalid HEAD /openapi.json")


def exercise_routes(command):
    for enabled in [False, True]:
        exercise_mode(command, enabled)


def exercise_mode(command, enabled):
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    env = dict(os.environ, KUMIR_BIND=f"127.0.0.1:{port}", KUMIR_WORKERS="2")
    for key in list(env):
        if key.startswith(("KUMIR_OPENAPI", "KUMIR_CORS_")):
            del env[key]
    if enabled:
        env.update(KUMIR_CORS_ORIGINS="https://app.example,http://localhost:5173",
                   KUMIR_CORS_CREDENTIALS="1", KUMIR_OPENAPI="1",
                   KUMIR_OPENAPI_TITLE="PROD", KUMIR_OPENAPI_VERSION="v2")
    process = subprocess.Popen(command, env=env)

    def request(method, path, body, status, expected, allow=None):
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
        try:
            conn.request(method, path, body=body.encode())
            response = conn.getresponse()
            data = response.read()
            if allow is not None and response.getheader("Allow") != allow:
                raise RuntimeError((path, response.getheader("Allow")))
            if status == 204:
                if response.status != 204 or data or response.getheader("Content-Length") is not None:
                    raise RuntimeError("invalid OPTIONS response")
                return
            if (response.status != status or data != expected.encode()
                    or int(response.getheader("Content-Length")) != len(expected.encode())):
                raise RuntimeError((method, path, response.status, data[:128]))
        finally:
            conn.close()

    def profile(i, invalid=False):
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
        try:
            name = f'Астольфо "{i}"\\тест\nимя'
            headers = {"Content-Type": "application/json"}
            tag = f"req-{i}" if i % 3 else ""
            if tag:
                headers["x-request-ID"] = tag
            doc = {"user": {"name": " " if invalid else f" {name} "}}
            conn.request("POST", f"/users?city=%D0%A2+%26+{i}",
                         json.dumps(doc, ensure_ascii=False).encode(), headers)
            response = conn.getresponse()
            data = response.read()
            expected = {"error": "Нужно имя"} if invalid else {"name": name, "city": f"Т & {i}"}
            if (response.status != (422 if invalid else 201)
                    or response.getheader("Content-Type") != "application/json"
                    or response.getheader("X-Request-Id") != (None if invalid else tag)
                    or int(response.getheader("Content-Length")) != len(data)
                    or json.loads(data) != expected):
                raise RuntimeError((i, response.status, response.getheaders(), data[:200]))
        finally:
            conn.close()

    def echo(i):
        profile(i, invalid=i % 5 == 0)
        city = ("SPB", "MSK", "Paris")[i % 3]
        guest = f"гость {i}" if i % 4 else ""
        prefix = "Hello, " if city == "Paris" else "Привет, "
        expected = f"{prefix}{guest} ({city})" if guest else "Представься!"
        request("POST", f"/greet/{city}", f"  {guest}  ", 200, expected)
        text = f"заметка {i}"
        request("PUT", f"/notes/{i}", text, 200, f"{i}: {text.upper()}")

    try:
        for _ in range(100):
            if process.poll() is not None:
                raise RuntimeError(f"router exited with {process.returncode}")
            try:
                request("GET", "/hello/team", "", 200, "Kumir 3")
                break
            except ConnectionRefusedError:
                time.sleep(0.05)
        else:
            raise RuntimeError("router failed to start")
        cors_openapi(port, enabled)
        if not enabled:
            return
        request("GET", "/hello/Astolfo?color=pink", "", 200, "Привет, Astolfo!")
        for name in ("%2F%20", "a" * 4081, "z" * 4082):
            request("GET", f"/hello/{name}?ignored=1", "", 200, f"Привет, {name}!")
        request("GET", "/hello/", "", 404, "")
        request("GET", "/hello/a/b", "", 404, "")
        request("GET", "/echo", "", 405, "", "OPTIONS, POST")
        # http.client suppresses HEAD bodies, so check the actual bytes through EOF.
        with socket.create_connection(("127.0.0.1", port), timeout=5) as sock:
            sock.sendall(b"HEAD /hello/Astolfo HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            with sock.makefile("rb") as stream:
                headers, body = stream.read().split(b"\r\n\r\n", 1)
            length = len("Привет, Astolfo!".encode())
            if (not headers.startswith(b"HTTP/1.1 200 ") or body
                    or f"Content-Length: {length}".encode() not in headers.split(b"\r\n")):
                raise RuntimeError("invalid HEAD response")
        with socket.create_connection(("127.0.0.1", port), timeout=5) as sock:
            sock.sendall(b"HEAD /hello/team HTTP/1.1\r\nHost: localhost\r\n\r\n"
                         b"GET /hello/team HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            with sock.makefile("rb") as stream:
                head, get, body = stream.read().split(b"\r\n\r\n", 2)
            if (not head.startswith(b"HTTP/1.1 200 ") or b"Content-Length: 7" not in head.split(b"\r\n")
                    or not get.startswith(b"HTTP/1.1 200 ") or body != b"Kumir 3"):
                raise RuntimeError("literal HEAD or pipelined GET failed")
        request("OPTIONS", "/hello/team", "", 204, "", "OPTIONS, GET, HEAD")
        request("OPTIONS", "/notes/7", "", 204, "", "OPTIONS, PUT, PATCH, DELETE")
        request("PATCH", "/notes/7", "  тест  ", 200, "7: тест")
        request("PATCH", "/notes/8", "", 200, "8: ")
        request("DELETE", "/notes/7", "", 200, "DELETE 7")
        request("POST", "/notes/7", "", 405, "", "OPTIONS, PUT, PATCH, DELETE")
        request("POST", "/echo", "  привет!  ", 200, "привет!")
        request("POST", "/echo", "ё" * 32768, 200, "ё" * 32768)
        request("POST", "/users", "{invalid", 400, "")
        request("GET", "/lookup", "", 400, "Нужен key")
        request("GET", "/lookup?key=first&key=second", "", 200, "first")
        request("GET", "/lookup?key=%GG", "", 400, "")
        request("GET", "/lookup?key=%FF", "", 400, "")
        for value in [True, None, [1, "ёж", False], {"a": 1}, 'a"b']:
            request("POST", "/envelope", json.dumps({"payload": value}), 200,
                    json.dumps({"data": value, "ok": True, "tag": ""},
                               separators=(",", ":"), ensure_ascii=False))
        persistent(port)
        profile(1)
        profile(2, invalid=True)
        with ThreadPoolExecutor(max_workers=16) as pool:
            list(pool.map(echo, range(128)))
        print("Route checks passed", command)
    finally:
        if process.poll() is None:
            process.kill()
        process.wait(timeout=5)


if __name__ == "__main__":
    exercise_routes(sys.argv[1:])
