"""Exercise only the disposable container started by container.sh --test."""
import http.client
import json
import sys
import time


def request(port, method, path, data=None, status=200):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=4)
    try:
        body = None if data is None else json.dumps(data)
        conn.request(method, path, body, {"Content-Type": "application/json"})
        response = conn.getresponse()
        value = response.read()
        if response.status != status:
            raise RuntimeError((response.status, value))
        return json.loads(value)
    finally:
        conn.close()


def check(port, phase):
    for _ in range(60):
        try:
            if request(port, "GET", "/health") == {"ok": True}:
                break
        except (OSError, http.client.HTTPException):
            pass
        time.sleep(0.25)
    else:
        raise RuntimeError("Container did not become ready")
    path = "/api/progress"
    plan = dict(backend=True, api=True, web=False, mobile=False)
    if phase == "write":
        if request(port, "GET", path) != dict.fromkeys(plan, False):
            raise RuntimeError("Expected an empty volume")
        if request(port, "PUT", path, plan) != plan:
            raise RuntimeError("Update failed")
        request(port, "PUT", path, {"backend": 123}, 400)
    if request(port, "GET", path) != plan:
        raise RuntimeError("Saved state lost or corrupted")
    print("Container check passed", phase)


if __name__ == "__main__":
    check(int(sys.argv[1]), sys.argv[2])
