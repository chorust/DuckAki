from __future__ import annotations

import gzip
import hashlib
import json
import os
import shutil
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

from scripts import release_tools


class ReleaseToolTests(unittest.TestCase):
    def test_csv_rows_ignores_colored_duckdb_warnings(self) -> None:
        output = (
            "\x1b[90mWARNING:\n"
            "\x1b[00m\x1b[90mThe 'extension_directory' setting is deprecated and will be removed in a future release.\n"
            "\x1b[00mbca0c67\n"
        )
        self.assertEqual(release_tools._csv_rows(output), [["bca0c67"]])

    def test_validate_tag_accepts_current_and_prerelease_versions(self) -> None:
        current = release_tools._cargo_version()
        release_tools.validate_tag(f"v{current}")
        with mock.patch.object(release_tools, "_cargo_version", return_value="0.1.0-rc.1"):
            release_tools.validate_tag("v0.1.0-rc.1")

    def test_validate_tag_rejects_invalid_syntax(self) -> None:
        for tag in ("v01.2.3", "v1.2", "v1.2.3+build", "V1.2.3", "v1.2.3-rc_1", "v１.2.3"):
            with self.subTest(tag=tag), self.assertRaises(release_tools.ReleaseError):
                release_tools.validate_tag(tag)

    def test_validate_tag_rejects_more_than_32_ascii_bytes(self) -> None:
        tag = "v1.2.3-" + "a" * 26
        self.assertGreater(len(tag.encode("ascii")), 32)
        with self.assertRaisesRegex(release_tools.ReleaseError, "maximum is 32"):
            release_tools.validate_tag(tag)

    def test_validate_tag_requires_cargo_version_match(self) -> None:
        with self.assertRaisesRegex(release_tools.ReleaseError, "does not match Cargo.toml"):
            release_tools.validate_tag("v9.9.9")

    def test_matrix_is_github_include_object_with_all_combinations(self) -> None:
        matrix = json.loads(release_tools.matrix_json())
        self.assertEqual(set(matrix), {"include"})
        self.assertEqual(len(matrix["include"]), 16)
        pairs = {
            (item["duckdb_version"], item["platform"])
            for item in matrix["include"]
        }
        runtimes = release_tools._load_runtimes()
        self.assertEqual(
            pairs,
            {
                (version, platform["platform"])
                for version in runtimes["versions"]
                for platform in runtimes["platforms"]
            },
        )
        self.assertTrue(
            all(
                item["runner"]
                and item["cli_url"]
                and item["cli_sha256"]
                and item["cli_binary_sha256"]
                for item in matrix["include"]
            )
        )
        self.assertEqual(
            set(release_tools._expected_capabilities()),
            {
                ("stock_daily", "aki_stock_daily", "eastmoney"),
                ("stock_daily", "aki_stock_daily", "tencent"),
                ("stock_list", "aki_stock_list", "eastmoney"),
                ("stock_block_trades", "aki_stock_block_trades", "eastmoney"),
            },
        )

    def test_expected_capabilities_tracks_each_delivery_feature(self) -> None:
        with tempfile.TemporaryDirectory(prefix="duckaki-capabilities-") as temp_dir:
            root = Path(temp_dir)
            (root / "src").mkdir()
            (root / "src" / "core.rs").write_text(
                '''pub const SUPPORTED_SOURCE: &str = "eastmoney";
pub static DELIVERED_CAPABILITIES: &[Capability] = &[
    #[cfg(feature = "delivered-eastmoney")]
    Capability { dataset: "stock_daily", function_name: "aki_stock_daily", source: "eastmoney" },
    #[cfg(feature = "delivered-tencent-daily")]
    Capability { dataset: "stock_daily", function_name: "aki_stock_daily", source: "tencent" },
    #[cfg(feature = "delivered-eastmoney")]
    Capability { dataset: "stock_list", function_name: "aki_stock_list", source: "eastmoney" },
    #[cfg(feature = "delivered-eastmoney-block-trades")]
    Capability { dataset: "stock_block_trades", function_name: "aki_stock_block_trades", source: "eastmoney" },
];
''',
                encoding="utf-8",
            )
            cases = (
                (
                    ["delivered-eastmoney"],
                    {
                        ("stock_daily", "aki_stock_daily", "eastmoney"),
                        ("stock_list", "aki_stock_list", "eastmoney"),
                    },
                ),
                (
                    ["delivered-eastmoney", "delivered-tencent-daily"],
                    {
                        ("stock_daily", "aki_stock_daily", "eastmoney"),
                        ("stock_daily", "aki_stock_daily", "tencent"),
                        ("stock_list", "aki_stock_list", "eastmoney"),
                    },
                ),
                (
                    ["delivered-eastmoney", "delivered-eastmoney-block-trades"],
                    {
                        ("stock_daily", "aki_stock_daily", "eastmoney"),
                        ("stock_list", "aki_stock_list", "eastmoney"),
                        ("stock_block_trades", "aki_stock_block_trades", "eastmoney"),
                    },
                ),
                (
                    [
                        "delivered-eastmoney",
                        "delivered-tencent-daily",
                        "delivered-eastmoney-block-trades",
                    ],
                    {
                        ("stock_daily", "aki_stock_daily", "eastmoney"),
                        ("stock_daily", "aki_stock_daily", "tencent"),
                        ("stock_list", "aki_stock_list", "eastmoney"),
                        ("stock_block_trades", "aki_stock_block_trades", "eastmoney"),
                    },
                ),
            )
            with mock.patch.object(release_tools, "ROOT", root):
                manifest_path = root / "Cargo.toml"
                for features, expected in cases:
                    rendered = ", ".join(f'"{feature}"' for feature in features)
                    manifest_path.write_text(
                        f"[features]\ndefault = [{rendered}]\n",
                        encoding="utf-8",
                    )
                    with self.subTest(features=features):
                        self.assertEqual(set(release_tools._expected_capabilities()), expected)

    def test_capabilities_match_rejects_missing_and_duplicate_rows(self) -> None:
        expected = [
            ("stock_daily", "aki_stock_daily", "eastmoney"),
            ("stock_daily", "aki_stock_daily", "tencent"),
            ("stock_list", "aki_stock_list", "eastmoney"),
            ("stock_block_trades", "aki_stock_block_trades", "eastmoney"),
        ]
        self.assertTrue(release_tools._capabilities_match(expected, expected))
        self.assertFalse(release_tools._capabilities_match(expected, expected[:-1]))
        self.assertFalse(release_tools._capabilities_match(expected, expected + [expected[0]]))
        self.assertFalse(
            release_tools._capabilities_match(
                expected,
                expected + [("stock_daily", "other_function", "eastmoney")],
            )
        )

    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory(prefix="duckaki-release-tests-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.artifacts = self.root / "artifacts"
        self.artifacts.mkdir()
        self.output = self.root / "release-assets"
        self.env = mock.patch.dict(
            os.environ,
            {
                "GITHUB_SHA": "a" * 40,
                "DUCKAKI_RELEASE_TAG": "v0.1.0",
            },
        )
        self.env.start()
        self.addCleanup(self.env.stop)

    def _make_combo(
        self,
        version: str,
        platform: str,
        destination: Path,
        *,
        extension_bytes: bytes | None = None,
        passed: bool = True,
        gates: dict | None = None,
        cli_binary_sha256: str | None = None,
    ) -> tuple[Path, Path]:
        destination.mkdir(parents=True, exist_ok=True)
        runtime = release_tools._runtime_by_pair(release_tools._load_runtimes())[(version, platform)]
        combo_key = f"{version}-{platform}".encode("ascii")
        extension = destination / "duckaki.duckdb_extension"
        extension.write_bytes(extension_bytes if extension_bytes is not None else b"duckaki-binary:" + combo_key)
        resolved_gates = (
            gates
            if gates is not None
            else {gate: {"passed": passed} for gate in sorted(release_tools.REQUIRED_SMOKE_GATES)}
        )
        verification = destination / "verification.json"
        verification.write_text(
            json.dumps(
                {
                    "passed": passed,
                    "duckdb_version": version,
                    "platform": platform,
                    "extension_version": "v0.1.0",
                    "extension_sha256": hashlib.sha256(extension.read_bytes()).hexdigest(),
                    "duckdb_cli_sha256": (
                        cli_binary_sha256
                        if cli_binary_sha256 is not None
                        else runtime["cli_binary_sha256"]
                    ),
                    "duckdb_cli_archive_sha256": runtime["cli_sha256"],
                    "gates": resolved_gates,
                }
            ),
            encoding="utf-8",
        )
        license_path = release_tools.ROOT / "LICENSE"
        return release_tools.package(
            tag="v0.1.0",
            duckdb_version=version,
            platform=platform,
            extension_path=extension,
            verification_path=verification,
            license_path=license_path,
            output_dir=destination,
        )

    def _make_all_combos(self, *, omit: tuple[str, str] | None = None) -> list[tuple[Path, Path]]:
        created: list[tuple[Path, Path]] = []
        for runtime in release_tools._load_runtimes()["runtimes"]:
            pair = (runtime["duckdb_version"], runtime["platform"])
            if pair == omit:
                continue
            destination = self.artifacts / f"{pair[0]}-{pair[1]}"
            created.append(self._make_combo(*pair, destination))
        return created

    def test_package_writes_zip_manifest_and_deterministic_gzip(self) -> None:
        source = self.root / "source"
        zip_a, gzip_a = self._make_combo("v1.5.5", "osx_arm64", source / "a")
        zip_b, gzip_b = self._make_combo("v1.5.5", "osx_arm64", source / "b")
        self.assertEqual(gzip_a.read_bytes(), gzip_b.read_bytes())
        self.assertEqual(zip_a.read_bytes(), zip_b.read_bytes())
        with zipfile.ZipFile(zip_a) as archive:
            self.assertEqual(
                set(archive.namelist()),
                {"duckaki.duckdb_extension", "manifest.json", "verification.json", "LICENSE"},
            )
            extension = archive.read("duckaki.duckdb_extension")
            manifest = json.loads(archive.read("manifest.json"))
            verification = json.loads(archive.read("verification.json"))
            self.assertEqual(manifest["extension"], "duckaki")
            self.assertEqual(manifest["extension_tag"], "v0.1.0")
            self.assertEqual(manifest["duckdb_version"], "v1.5.5")
            self.assertEqual(manifest["platform"], "osx_arm64")
            self.assertFalse(manifest["signed"])
            self.assertEqual(manifest["extension_sha256"], hashlib.sha256(extension).hexdigest())
            self.assertTrue(verification["passed"])
        with gzip.open(gzip_a, "rb") as compressed:
            self.assertEqual(compressed.read(), extension)

    def test_package_refuses_to_overwrite_existing_assets(self) -> None:
        destination = self.root / "existing"
        zip_path, _ = self._make_combo("v1.5.5", "osx_arm64", destination)
        original = zip_path.read_bytes()
        with self.assertRaisesRegex(release_tools.ReleaseError, "refusing to overwrite"):
            self._make_combo("v1.5.5", "osx_arm64", destination)
        self.assertEqual(zip_path.read_bytes(), original)

    def test_assemble_rejects_missing_combinations(self) -> None:
        self._make_all_combos(omit=("v2.0.0", "osx_arm64"))
        with self.assertRaisesRegex(release_tools.ReleaseError, "matrix incomplete"):
            release_tools.assemble(artifacts_dir=self.artifacts, output_dir=self.output)
        self.assertFalse(self.output.exists())

    def test_assemble_rejects_duplicate_combinations(self) -> None:
        self._make_all_combos()
        source = self.artifacts / "v1.5.5-osx_arm64"
        duplicate = self.artifacts / "duplicate"
        duplicate.mkdir()
        shutil.copyfile(next(source.glob("*.zip")), duplicate / next(source.glob("*.zip")).name)
        with self.assertRaisesRegex(release_tools.ReleaseError, "duplicate release combo"):
            release_tools.assemble(artifacts_dir=self.artifacts, output_dir=self.output)
        self.assertFalse(self.output.exists())

    def test_assemble_rejects_zip_gzip_sha256_mismatch(self) -> None:
        created = self._make_all_combos()
        _, gzip_path = created[0]
        gzip_path.write_bytes(gzip.compress(b"tampered binary", mtime=0))
        with self.assertRaisesRegex(release_tools.ReleaseError, "gzip contents do not match"):
            release_tools.assemble(artifacts_dir=self.artifacts, output_dir=self.output)
        self.assertFalse(self.output.exists())

    def test_assemble_outputs_all_assets_manifest_and_sha256sums(self) -> None:
        self._make_all_combos()
        manifest = release_tools.assemble(artifacts_dir=self.artifacts, output_dir=self.output)
        self.assertEqual(manifest["extension_tag"], "v0.1.0")
        self.assertEqual(manifest["source_commit"], "a" * 40)
        self.assertEqual(len(manifest["combinations"]), 16)
        self.assertEqual(len(list(self.output.glob("*.zip"))), 16)
        self.assertEqual(len(list(self.output.glob("*.duckdb_extension.gz"))), 16)
        self.assertTrue((self.output / "manifest.json").is_file())
        self.assertTrue((self.output / "SHA256SUMS").is_file())

        checksum_lines = (self.output / "SHA256SUMS").read_text(encoding="utf-8").splitlines()
        self.assertEqual(len(checksum_lines), 33)
        for line in checksum_lines:
            expected_hash, filename = line.split("  ", 1)
            self.assertEqual(hashlib.sha256((self.output / filename).read_bytes()).hexdigest(), expected_hash)

    def test_assemble_refuses_to_overwrite_existing_release(self) -> None:
        self._make_all_combos()
        self.output.mkdir()
        marker = self.output / "manifest.json"
        marker.write_text("existing release", encoding="utf-8")
        with self.assertRaisesRegex(release_tools.ReleaseError, "refusing to overwrite existing release"):
            release_tools.assemble(artifacts_dir=self.artifacts, output_dir=self.output)
        self.assertEqual(marker.read_text(encoding="utf-8"), "existing release")

    def test_package_rejects_empty_or_incomplete_gates(self) -> None:
        for label, bad_gates in (
            ("empty", {}),
            ("missing_required", {"cli_version_and_platform": {"passed": True}}),
            (
                "non_dict_gate",
                {
                    **{gate: {"passed": True} for gate in release_tools.REQUIRED_SMOKE_GATES},
                    "extra": "not-a-dict",
                },
            ),
        ):
            with self.subTest(case=label):
                with self.assertRaisesRegex(release_tools.ReleaseError, "required verification gates"):
                    self._make_combo("v1.5.5", "osx_arm64", self.root / f"bad-{label}", gates=bad_gates)

    def test_package_and_assemble_reject_cli_binary_sha256_mismatch(self) -> None:
        with self.assertRaisesRegex(release_tools.ReleaseError, "pinned CLI binary SHA256"):
            self._make_combo(
                "v1.5.5",
                "osx_arm64",
                self.root / "bad-cli-sha",
                cli_binary_sha256="0" * 64,
            )

        created = self._make_all_combos()
        zip_path, _ = created[0]
        with zipfile.ZipFile(zip_path, "r") as zin:
            files = {name: zin.read(name) for name in zin.namelist()}
        verification = json.loads(files["verification.json"])
        verification["duckdb_cli_sha256"] = "0" * 64
        files["verification.json"] = json.dumps(verification).encode("utf-8")
        release_tools._write_deterministic_zip(zip_path, files)
        with self.assertRaisesRegex(release_tools.ReleaseError, "duckdb_cli_sha256 mismatch"):
            release_tools.assemble(artifacts_dir=self.artifacts, output_dir=self.output)
        self.assertFalse(self.output.exists())

    def test_assemble_rejects_missing_required_gates_in_zip(self) -> None:
        created = self._make_all_combos()
        zip_path, _ = created[0]
        with zipfile.ZipFile(zip_path, "r") as zin:
            files = {name: zin.read(name) for name in zin.namelist()}
        verification = json.loads(files["verification.json"])
        verification["gates"] = {}
        files["verification.json"] = json.dumps(verification).encode("utf-8")
        release_tools._write_deterministic_zip(zip_path, files)
        with self.assertRaisesRegex(release_tools.ReleaseError, "verification did not pass"):
            release_tools.assemble(artifacts_dir=self.artifacts, output_dir=self.output)
        self.assertFalse(self.output.exists())


if __name__ == "__main__":
    unittest.main()
