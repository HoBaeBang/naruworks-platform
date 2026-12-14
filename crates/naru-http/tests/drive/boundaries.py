"""부모 Axum 프로세스의 업로드 경계와 RSS를 검사한다. Python 표준 라이브러리만 사용한다."""
import hashlib
import http.client
import json
import os
from pathlib import Path
import subprocess
import sys
import time

port, root, session, csrf = json.load(sys.stdin)
storage = Path(root)
headers = {"Cookie": f"naru_session={session}", "X-CSRF-Token": csrf}
GIB = 1 << 30
BLOCK = b"B" * (64 * 1024)
END = b"\r\n--naru--\r\n"


def rss():
    return int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(os.getppid())]))


def begin(size):
    start = (b'--naru\r\nContent-Disposition: form-data; name="file"; '
             + f'filename="size-{size}.bin"\r\n\r\n'.encode())
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=60)
    conn.request("POST", "/api/v1/drive/uploads/file", start, {
        **headers, "Content-Type": "multipart/form-data; boundary=naru",
        "Content-Length": str(len(start) + size + len(END)),
    })
    return conn


def request(method, path, status, body=None):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    conn.request(method, "/api/v1/drive/" + path, body, {
        **headers, "Content-Type": "application/json",
    })
    response = conn.getresponse()
    assert response.status == status
    result = json.load(response) if status != 204 else None
    conn.close()
    return result


def listing():
    items = request("GET", "items", 200)["items"]
    return {item["name"]: item["sizeBytes"] for item in items}


def temporary():
    return list((storage / ".tmp").glob("*"))


def eventually(check):
    for _ in range(100):
        if check():
            return
        time.sleep(0.05)
    raise AssertionError("저장소 상태 전환 시간 초과")


# 임시 파일이 실제로 기록된 시점에서 연결을 끊는다.
partial = begin(GIB)
partial.send(BLOCK)
eventually(lambda: any(p.stat().st_size for p in temporary()))
assert listing() == {}
partial.close()
eventually(lambda: not temporary())
assert listing() == {}

# 첫 파트가 저장된 상태에서 두 번째 파트 전송을 중단하고 브라우저처럼 취소한다.
upload_id = request("POST", "uploads/sessions", 201, '{"name":"split.bin"}')["uploadId"]
path = f"uploads/sessions/{upload_id}"
request("PUT", path + "/parts/1", 200, BLOCK)
part = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
part.request("PUT", "/api/v1/drive/" + path + "/parts/2", BLOCK, {
    **headers, "Content-Length": str(2 * len(BLOCK)),
})
eventually(lambda: any(p.stat().st_size for p in temporary()))
assert listing() == {}
part.close()
request("DELETE", path, 204)
eventually(lambda: not temporary())
assert not (storage / ".uploads" / upload_id).exists()
assert listing() == {}

expected = {}
expected_sha256 = {}
baseline = rss()
peak = baseline
for size, status in [(0, 422), (1, 201), (GIB, 201), (GIB + 1, 413)]:
    conn = begin(size)
    sent = hashlib.sha256()
    for offset in range(0, size, len(BLOCK)):
        # 위치마다 다른 합성 바이트를 만들어 청크 순서가 바뀌어도 검출한다.
        source = hashlib.shake_256(offset.to_bytes(8, "big"))
        chunk = source.digest(min(len(BLOCK), size - offset))
        sent.update(chunk)
        conn.send(chunk)
        if offset % (8 * 1024 * 1024) == 0:
            peak = max(peak, rss())
    conn.send(END)
    response = conn.getresponse()
    peak = max(peak, rss())
    print(f"{size} B → {response.status}", flush=True)
    assert response.status == status
    result = json.load(response)
    conn.close()
    if status == 201:
        assert result["sizeBytes"] == size
        expected[f"size-{size}.bin"] = size
        expected_sha256[size] = sent.digest()
    else:
        assert result["code"] == ("EMPTY_FILE" if size == 0 else "FILE_TOO_LARGE")
    assert listing() == expected
    assert not temporary()
    sizes = [p.stat().st_size for p in (storage / "objects").glob("*/*")]
    assert sorted(sizes) == sorted(expected.values())

print(f"서버 RSS(KiB) 기준 {baseline}, 최대 관측 {peak}, 증가 {peak - baseline}")
assert peak - baseline <= 64 * 1024

# RSS 측정 후 수락된 두 크기의 실제 객체를 한 청크씩 독립적으로 읽는다.
for path in (storage / "objects").glob("*/*"):
    size = path.stat().st_size
    stored = hashlib.sha256()
    with path.open("rb") as file:
        while chunk := file.read(len(BLOCK)):
            stored.update(chunk)
    assert stored.digest() == expected_sha256.pop(size), f"{size} B 저장 내용 불일치"
    print(f"{size} B 전송·저장 SHA-256 일치")
assert not expected_sha256
