import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
# Protocol example rewritten by Bump version: {"protocol":1,"version":"0.1.0",...}
VERSION_CASE = {"protocol": 1, "version": None, "cli": "parakeet-cli",
                "defaultModel": "nvidia/parakeet-tdt-0.6b-v3",
                "parakeet-rs": "0.5.0", "onnxruntime": "linked statically"}


def json_line(value):
    # serde_json orders object keys, so the expected bytes are sorted too.
    return (json.dumps(value, ensure_ascii=False, separators=(",", ":"), sort_keys=True) + "\n").encode("utf-8")


def error_line(code, message, details=None):
    error = {"code": code, "message": message}
    if details is not None:
        error["details"] = details
    return json_line({"protocol": 1, "error": error})


class RustCLI(unittest.TestCase):
    language = "rust"
    tools = ("cargo", "rustc")

    @classmethod
    def setUpClass(cls):
        selected = os.environ.get("TEST_CLI_LANGUAGE")
        if selected not in (None, "none", "rust"):
            raise unittest.SkipTest("TEST_CLI_LANGUAGE selects " + selected)
        if selected == "none":
            raise unittest.SkipTest("CLI toolchains disabled by TEST_CLI_LANGUAGE=none")
        config = json.loads((ROOT / "template.json").read_text(encoding="utf-8"))
        if config.get("language") != "rust":
            raise RuntimeError("template.json must configure the rust CLI")
        cls.version = json.loads((ROOT / "package.json").read_text(encoding="utf-8"))["version"]
        cls.executable_name = config["cli"]
        missing = [tool for tool in cls.tools if shutil.which(tool) is None]
        if missing:
            raise RuntimeError("rust toolchain unavailable: " + ", ".join(missing))
        scratch = tempfile.TemporaryDirectory(prefix=".cli-test path ", dir=Path(__file__).parent)
        cls.addClassCleanup(scratch.cleanup)
        root = Path(scratch.name)
        source = root / "source"
        shutil.copytree(ROOT / "cli", source)
        environment = os.environ.copy()
        environment.pop("CARGO_BUILD_TARGET", None)
        environment["CARGO_TARGET_DIR"] = str(root / "target")
        # The bundled ONNX Runtime makes a cold release build the slow step.
        result = subprocess.run(
            ["cargo", "build", "--release", "--locked"],
            cwd=source, env=environment, capture_output=True, timeout=1800,
        )
        if result.returncode:
            raise RuntimeError(
                "cargo build failed\n"
                + result.stdout.decode("utf-8", errors="replace")
                + result.stderr.decode("utf-8", errors="replace")
            )
        execution_directory = root / "executables with spaces"
        execution_directory.mkdir()
        name = cls.executable_name + (".exe" if os.name == "nt" else "")
        cls.executable = execution_directory / name
        shutil.copy2(root / "target" / "release" / name, cls.executable)
        cls.cache = root / "模型 cache"

    def run_cli(self, arguments, status, stdout=None, stderr=None, timeout=30):
        result = subprocess.run(
            [os.fspath(self.executable), *arguments], capture_output=True, timeout=timeout
        )
        self.assertEqual(result.returncode, status, result.stderr.decode("utf-8", errors="replace"))
        if stdout is not None:
            self.assertEqual(result.stdout, stdout)
        if stderr is not None:
            self.assertEqual(result.stderr, stderr)
        return result

    def test_version(self):
        expected = dict(VERSION_CASE, version=self.version)
        self.run_cli(["--version"], 0, json_line(expected), b"")

    def test_backends_lists_the_static_cpu_build(self):
        result = self.run_cli(["backends"], 0, stderr=b"")
        payload = json.loads(result.stdout)
        self.assertEqual(payload["protocol"], 1)
        available = {entry["id"] for entry in payload["backends"] if entry["available"]}
        self.assertEqual(available, {"cpu", "auto"})
        for entry in payload["backends"]:
            if not entry["available"]:
                self.assertIn("not compiled", entry["note"])

    def test_models_list_is_the_registry(self):
        result = self.run_cli(["models", "list", "--cache-dir", os.fspath(self.cache)], 0, stderr=b"")
        payload = json.loads(result.stdout)
        self.assertEqual(payload["protocol"], 1)
        self.assertEqual(payload["cacheDir"], os.fspath(self.cache))
        ids = [model["id"] for model in payload["models"]]
        self.assertEqual(ids[0], "nvidia/parakeet-tdt-0.6b-v3")
        self.assertIn("nvidia/parakeet-ctc-0.6b", ids)
        for model in payload["models"]:
            self.assertIn(model["status"], ("supported", "unsupported"))
            self.assertFalse(model["installed"])
            self.assertIsNone(model["path"])
            if model["status"] == "supported":
                self.assertTrue(model["requiredFiles"])

    def test_models_info_names_a_missing_directory(self):
        path = self.cache / "missing model"
        self.run_cli(
            ["models", "info", "--model", os.fspath(path)], 3, b"",
            error_line(
                "model_error",
                '--model "' + os.fspath(path) + '" is not an existing directory',
                {"path": os.fspath(path), "reason": "not_a_directory"},
            ),
        )

    def test_transcribe_needs_an_input_file(self):
        self.run_cli(
            ["transcribe"], 2, b"",
            error_line("invalid_arguments",
                       "transcribe needs --input <file.wav>; use serve for live audio"),
        )

    def test_stdin_source_is_refused(self):
        self.run_cli(
            ["serve", "--source", "stdin"], 2, b"",
            error_line("unsupported_option",
                       "--source stdin is not supported; raw PCM needs explicit framing"),
        )

    def test_download_names_an_unknown_model(self):
        result = self.run_cli(
            ["models", "download", "--id", "nvidia/does-not-exist", "--cache-dir",
             os.fspath(self.cache)], 3, b"",
        )
        payload = json.loads(result.stderr)
        self.assertEqual(payload["error"]["code"], "model_error")
        self.assertIn("nvidia/does-not-exist", payload["error"]["message"])

    def test_options_are_checked_per_command(self):
        cases = [
            (["models", "download", "--id", "nvidia/x", "--model-id", "nvidia/x"],
             'option "--model-id" is not accepted by models download'),
            (["devices", "--model", "x"], 'option "--model" is not accepted by devices'),
            (["transcribe", "--mdel", "x"], 'unknown option "--mdel"'),
            (["transcribe", "--model"], 'option "--model" requires a value'),
        ]
        for arguments, message in cases:
            with self.subTest(arguments=arguments):
                self.run_cli(arguments, 2, b"", error_line("invalid_arguments", message))

    def test_unknown_commands_are_rejected(self):
        for arguments in ([], ["unknown"], ["GREET"]):
            with self.subTest(arguments=arguments):
                result = self.run_cli(arguments, 2, b"")
                payload = json.loads(result.stderr)
                self.assertEqual(payload["error"]["code"], "invalid_arguments")
                self.assertTrue(payload["error"]["message"])

    def test_unicode_paths_survive_the_argument_parser(self):
        path = self.cache / "音声 café 😀" / "model"
        result = self.run_cli(["models", "info", "--model", os.fspath(path)], 3, b"")
        payload = json.loads(result.stderr)
        self.assertIn(os.fspath(path), payload["error"]["details"]["path"])

    def test_help_is_not_json(self):
        result = self.run_cli(["--help"], 0, stderr=b"")
        text = result.stdout.decode("utf-8")
        self.assertIn("parakeet-cli", text)
        self.assertIn("transcribe", text)
        self.assertIn("serve", text)


if __name__ == "__main__":
    unittest.main()
