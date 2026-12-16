#!/usr/bin/env python3
import datetime
import fcntl
import pathlib
import shlex
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[4]

def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else ''
    if mode == 'doctor' and len(sys.argv) == 2:
        sys.path.insert(0, str(ROOT / 'tests'))
        from ui.wayland import check_environment
        try:
            check_environment()
        except RuntimeError as error:
            raise SystemExit(str(error)) from error
        for path in ('Cargo.lock', 'tests/ui/test_production.py', 'target/debug/reader',
                     'target/debug/reader-driver', 'target/debug/examples/reader-input'):
            if not (ROOT / path).is_file():
                raise SystemExit(f'缺少 {path}，请检查仓库或先运行 verify.py ui')
        subprocess.run(['cargo', 'metadata', '--locked', '--offline', '--no-deps', '--format-version=1'], cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
        print('Wayland 测试工具、源码与本地构建产物可用，未检查二进制是否包含最新改动。')
        return
    if mode not in ('unit', 'ui', 'integration'):
        raise SystemExit('用法：verify.py doctor 或 verify.py unit|integration|ui [-k 名称] [--list] [--skip-build] [--[no-]screenshots]')
    command = [sys.executable, 'tests/run.py', *sys.argv[1:]]
    if '--list' in command or '--help' in command or '-h' in command:
        raise SystemExit(subprocess.call(command, cwd=ROOT))
    artifacts = ROOT / 'target/test-results'
    artifacts.mkdir(parents=True, exist_ok=True)
    with (artifacts / 'verification.lock').open('w') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        evidence = ROOT / 'target/verification' / (datetime.datetime.now().strftime('%Y%m%d-%H%M%S-%f') + '-' + mode)
        evidence.mkdir(parents=True)
        (evidence / 'command.txt').write_text(shlex.join(command) + '\n')
        (evidence / 'revision.txt').write_bytes(subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT))
        if mode == 'ui':
            for source in ('test_production.py', 'wayland.py', 'input.rs'):
                (evidence / source).write_bytes((ROOT / 'tests/ui' / source).read_bytes())
        started = datetime.datetime.now().timestamp()
        try:
            with (evidence / 'transcript.log').open('w') as log:
                result = subprocess.run(command, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT)
            (evidence / 'exit-code.txt').write_text(str(result.returncode) + '\n')
            if result.returncode:
                print((evidence / 'transcript.log').read_text()[-2000:], file=sys.stderr)
        finally:
            for path in artifacts.iterdir():
                if path.is_file() and path.name != 'verification.lock' and path.stat().st_mtime >= started:
                    (evidence / path.name).write_bytes(path.read_bytes())
            print(evidence)
        raise SystemExit(result.returncode)

if __name__ == '__main__':
    main()
