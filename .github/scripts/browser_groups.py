"""docs_sync의 기본 제외 브라우저 시험을 분배하고 실제 통과 목록을 대조한다."""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

GROUPS = 4
MIN_TESTS = 77  # 병렬화 도입 시점의 하한. 추가 시험은 libtest에서 자동 수집한다.


def discover(binary):
    listing = subprocess.check_output(
        [binary, "browser_live", "--ignored", "--list", "--color", "never"], text=True
    )
    names = re.findall(r"^(\S*browser_live\S*): test$", listing, re.MULTILINE)
    if not listing.rstrip().endswith(f"\n{len(names)} tests, 0 benchmarks"):
        raise ValueError("libtest 목록과 시험 수가 일치하지 않습니다.")
    return sorted(names)


def partition(names):
    if len(names) < MIN_TESTS or len(set(names)) != len(names):
        raise ValueError("브라우저 시험 수가 줄었거나 이름이 중복됐습니다.")
    groups = [names[i::GROUPS] for i in range(GROUPS)]
    if not all(groups):
        raise ValueError("빈 브라우저 시험 그룹입니다.")
    return groups


def run_group(binary, number):
    if not os.environ.get("DATABASE_URL"):
        raise ValueError("시험용 PostgreSQL이 필요합니다.")
    if number not in range(1, GROUPS + 1):
        raise ValueError("잘못된 그룹 번호입니다.")
    expected = partition(discover(binary))[number - 1]
    started = time.monotonic()
    print(f"{number}그룹 {len(expected)}건 시작", flush=True)
    # Cargo와 같은 작업 디렉터리에서 실행한다. 긴 이름의 부분 일치를 막는다.
    result = subprocess.run(
        [binary, "--ignored", "--exact", "--test-threads=1", "--nocapture",
         "--color", "never", *expected],
        cwd="crates/naru-http", stdout=subprocess.PIPE, text=True,
    )
    passed = re.findall(r"^test (\S+) \.\.\. ok$", result.stdout, re.MULTILINE)
    print(f"{number}그룹 {len(passed)}건 통과, {time.monotonic() - started:.1f}초")
    if result.returncode or sorted(passed) != expected:
        print("통과 미확인", sorted(set(expected) - set(passed)), file=sys.stderr)
        raise RuntimeError(f"{number}그룹 실행 실패 또는 결과 불일치")
    return passed


def verify(names, directory):
    expected = partition(names)
    files = {directory / f"group-{i}.json" for i in range(1, GROUPS + 1)}
    if set(directory.iterdir()) != files:
        raise ValueError("그룹 결과 파일이 누락됐거나 추가됐습니다.")
    for i, group in enumerate(expected, 1):
        actual = json.loads((directory / f"group-{i}.json").read_text())
        if sorted(actual) != group:
            raise ValueError(f"{i}그룹 통과 목록이 계획과 다릅니다.")
    print(f"브라우저 시험 {len(names)}건을 {GROUPS}개 그룹에서 한 번씩 통과했습니다.")


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["list", binary]:
            tests = discover(binary)
            partition(tests)
            print(json.dumps(tests))
        case ["run", binary, number]:
            passed = run_group(Path(binary).resolve(), int(number))
            Path(f"group-{number}.json").write_text(json.dumps(passed))
        case ["verify", directory]:
            verify(json.loads(os.environ["BROWSER_TESTS"]), Path(directory))
        case _:
            sys.exit("사용법: list 실행파일 | run 실행파일 그룹번호 | verify 결과폴더")
