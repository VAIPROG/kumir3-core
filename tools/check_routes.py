"""Run the same HTTP route contract against CLI and standalone builds."""
from concurrent.futures import ThreadPoolExecutor
import http.client
import os
import socket
import subprocess
import sys
import time


def exercise_routes(command):
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    env = dict(os.environ, KUMIR_BIND=f"127.0.0.1:{port}", KUMIR_WORKERS="2")
    process = subprocess.Popen(command, env=env)

    def request(method, path, body, status, expected):
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
        try:
            conn.request(method, path, body=body.encode())
            response = conn.getresponse()
            data = response.read()
            if (response.status != status or data != expected.encode()
                    or int(response.getheader("Content-Length")) != len(data)):
                raise RuntimeError((method, path, response.status, data[:128]))
        finally:
            conn.close()

    def echo(i):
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
        request("GET", "/hello/Astolfo?color=pink", "", 200, "Привет, Astolfo!")
        request("GET", "/hello/", "", 404, "")
        request("GET", "/hello/a/b", "", 404, "")
        request("GET", "/echo", "", 405, "")
        request("POST", "/echo", "  привет!  ", 200, "привет!")
        request("POST", "/echo", "ё" * 32768, 200, "ё" * 32768)
        with ThreadPoolExecutor(max_workers=16) as pool:
            list(pool.map(echo, range(128)))
        print("Route checks passed", command)
    finally:
        if process.poll() is None:
            process.kill()
        process.wait(timeout=5)


if __name__ == "__main__":
    exercise_routes(sys.argv[1:])
