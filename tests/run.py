import argparse
import os
import pathlib
import subprocess
import sys
import unittest

from support import RuntimeCase


ROOT = pathlib.Path(__file__).resolve().parents[1]
LAYERS = ("unit", "integration", "ui")


def test_cases(suite):
    for item in suite:
        if isinstance(item, unittest.TestSuite):
            yield from test_cases(item)
        else:
            yield item


def main():
    parser = argparse.ArgumentParser(description="运行 Reader 分层测试")
    parser.add_argument("layers", nargs="*", metavar="层", help="unit、integration、ui；默认全部")
    parser.add_argument("-k", action="append", metavar="名称", help="按用例完整名称中的片段筛选，可重复指定")
    parser.add_argument("--list", action="store_true", help="只列出匹配的用例")
    parser.add_argument("--skip-build", action="store_true", help="复用已构建的二进制")
    parser.add_argument("--screenshots", action=argparse.BooleanOptionalAction,
                        help="保存额外的桌面截图，默认仅在未筛选用例时开启")
    args = parser.parse_args()
    suite = unittest.TestSuite()
    selected_layers = set()
    for layer in args.layers or LAYERS:
        if layer not in LAYERS:
            parser.error(f"未知测试层：{layer}")
        directory = ROOT / "tests" / layer
        if not directory.is_dir():
            parser.error(f"测试层尚未建立：{layer}")
        loader = unittest.TestLoader()
        cases = loader.discover(str(directory), pattern="test_*.py", top_level_dir=str(ROOT / "tests"))
        if loader.errors:
            parser.error("\n".join(loader.errors))
        if not cases.countTestCases():
            parser.error(f"测试层没有测试用例：{layer}")
        for case in test_cases(cases):
            if not args.k or any(name in case.id() for name in args.k):
                suite.addTest(case)
                selected_layers.add(layer)
    if not selected_layers:
        parser.error("没有匹配的测试，请用 --list 查看用例名称")
    if args.list:
        for case in suite:
            print(case.id())
        return 0
    if "ui" in selected_layers:
        from ui.wayland import check_environment
        try:
            check_environment()
        except RuntimeError as error:
            parser.error(str(error))
    needs_driver = "ui" in selected_layers or any(isinstance(case, RuntimeCase) for case in suite)
    if needs_driver and not args.skip_build:
        targets = ["-p", "reader-runtime", "--bin", "reader-driver"]
        if "ui" in selected_layers:
            targets.extend(["-p", "reader", "--bin", "reader", "--example", "reader-input"])
        result = subprocess.run(
            ["cargo", "build", "--locked", *targets, "--features", "test-support"],
            cwd=ROOT,
            check=False,
            timeout=1200,
        )
        if result.returncode:
            return result.returncode
    screenshots = args.screenshots if args.screenshots is not None else not args.k
    os.environ["READER_TEST_SCREENSHOTS"] = "1" if screenshots else "0"
    artifacts = ROOT / "target/test-results"
    artifacts.mkdir(parents=True, exist_ok=True)
    with (artifacts / "layers.log").open("w") as log:
        class Output:
            def write(self, value):
                sys.stderr.write(value)
                log.write(value)

            def flush(self):
                sys.stderr.flush()
                log.flush()

        return 0 if unittest.TextTestRunner(stream=Output(), verbosity=2).run(suite).wasSuccessful() else 1


if __name__ == "__main__":
    sys.exit(main())
