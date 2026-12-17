#!/usr/bin/env python3
"""Build and validate DuckAki GitHub Release artifacts using Python's stdlib."""

from __future__ import annotations

import argparse
import csv
import gzip
import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
try:
    import tomllib
except ModuleNotFoundError:
    try:
        import tomli as tomllib
    except ModuleNotFoundError:
        # Simple minimal toml parser for Cargo.toml version/name extraction
        class _SimpleToml:
            @staticmethod
            def loads(text):
                res = {}
                cur = res
                for line in text.splitlines():
                    line = line.strip()
                    if not line or line.startswith('#'): continue
                    if line.startswith('[') and line.endswith(']'):
                        section = line[1:-1].strip()
                        parts = section.split('.')
                        cur = res
                        for part in parts:
                            cur = cur.setdefault(part, {})
                    elif '=' in line:
                        k, v = line.split('=', 1)
                        k = k.strip()
                        v = v.strip()
                        if v.startswith("[") and v.endswith("]"):
                            v = [item.strip().strip('"').strip("'") for item in v[1:-1].split(",") if item.strip()]
                        else:
                            v = v.strip('"').strip("'")
                        cur[k] = v
                return res
        tomllib = _SimpleToml()
import zipfile
from pathlib import Path
from typing import Any, Sequence

ROOT = Path(__file__).resolve().parents[1]
RUNTIMES_PATH = ROOT / "release" / "runtimes.json"
TAG_PATTERN = re.compile(
    r"^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(-[0-9A-Za-z.-]+)?$",
    re.ASCII,
)
SUPPORTED_ENDPOINTS: dict[tuple[str, str, str], tuple[str, str]] = {
    ("stock_daily", "aki_stock_daily", "eastmoney"): (
        "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', "
        "DATE '2024-01-02', source='eastmoney');",
        "SELECT * FROM aki_stock_daily('INVALID', DATE '2024-01-01', "
        "DATE '2024-01-02', source='eastmoney');",
    ),
    ("stock_daily", "aki_stock_daily", "tencent"): (
        "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', "
        "DATE '2024-01-02', source='tencent');",
        "SELECT * FROM aki_stock_daily('INVALID', DATE '2024-01-01', "
        "DATE '2024-01-02', source='tencent');",
    ),
    ("stock_list", "aki_stock_list", "eastmoney"): (
        "SELECT * FROM aki_stock_list(source='eastmoney');",
        "SELECT * FROM aki_stock_list(source='invalid');",
    ),
    ("stock_block_trades", "aki_stock_block_trades", "eastmoney"): (
        "SELECT * FROM aki_stock_block_trades('sh601318', DATE '2024-01-01', "
        "DATE '2024-01-02', source='eastmoney');",
        "SELECT * FROM aki_stock_block_trades('INVALID', DATE '2024-01-01', "
        "DATE '2024-01-02', source='eastmoney');",
    ),
}
REQUIRED_SMOKE_GATES = frozenset(
    {
        "cli_binary_sha256",
        "cli_version_and_platform",
        "local_install_and_load",
        "extension_version",
        "registered_datasets",
        "external_access_disabled",
        "invalid_arguments",
    }
)
SHA256_PATTERN = re.compile(r"^[0-9a-f]{64}$")


class ReleaseError(Exception):
    """An expected release validation or packaging failure."""


def _read_json(path: Path) -> Any:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise ReleaseError(f"cannot read JSON file {path}: {exc}") from exc


def _load_runtimes() -> dict[str, Any]:
    data = _read_json(RUNTIMES_PATH)
    if not isinstance(data, dict):
        raise ReleaseError(f"{RUNTIMES_PATH} must contain a JSON object")
    versions = data.get("versions")
    platforms = data.get("platforms")
    runtimes = data.get("runtimes")
    if not isinstance(versions, list) or not all(isinstance(item, str) for item in versions):
        raise ReleaseError("release/runtimes.json must define a versions array")
    if not isinstance(platforms, list) or not all(
        isinstance(item, dict) and isinstance(item.get("platform"), str)
        for item in platforms
    ):
        raise ReleaseError("release/runtimes.json must define platform objects")
    if not isinstance(runtimes, list) or not all(isinstance(item, dict) for item in runtimes):
        raise ReleaseError("release/runtimes.json must define runtime objects")

    expected = {
        (version, platform["platform"])
        for version in versions
        for platform in platforms
    }
    pairs: list[tuple[str, str]] = []
    for runtime in runtimes:
        version = runtime.get("duckdb_version")
        platform = runtime.get("platform")
        if not isinstance(version, str) or not isinstance(platform, str):
            raise ReleaseError("each runtime needs duckdb_version and platform strings")
        pairs.append((version, platform))
        for field in (
            "crate_version",
            "runner",
            "cli_url",
            "cli_sha256",
            "cli_binary_sha256",
            "cli_archive_type",
        ):
            value = runtime.get(field)
            if not isinstance(value, str) or not value:
                raise ReleaseError(f"runtime {version}/{platform} has no {field}")
        for hash_field in ("cli_sha256", "cli_binary_sha256"):
            if SHA256_PATTERN.fullmatch(runtime[hash_field]) is None:
                raise ReleaseError(
                    f"runtime {version}/{platform} has invalid {hash_field}: {runtime[hash_field]!r}"
                )
    if len(pairs) != len(set(pairs)):
        raise ReleaseError("release/runtimes.json contains duplicate version/platform pairs")
    if set(pairs) != expected:
        missing = sorted(expected - set(pairs))
        extra = sorted(set(pairs) - expected)
        raise ReleaseError(f"runtime matrix is incomplete (missing={missing}, extra={extra})")
    return data


def _runtime_by_pair(data: dict[str, Any]) -> dict[tuple[str, str], dict[str, Any]]:
    return {
        (item["duckdb_version"], item["platform"]): item
        for item in data["runtimes"]
    }


def _cargo_version() -> str:
    try:
        metadata = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        version = metadata["package"]["version"]
    except (OSError, KeyError, ValueError) as exc:
        raise ReleaseError(f"cannot read package.version from Cargo.toml: {exc}") from exc
    if not isinstance(version, str):
        raise ReleaseError("Cargo.toml package.version must be a string")
    for manifest_path in sorted((ROOT / "release" / "duckdb").glob("*/Cargo.toml")):
        try:
            pinned_version = tomllib.loads(manifest_path.read_text(encoding="utf-8"))["package"]["version"]
        except (OSError, KeyError, ValueError) as exc:
            raise ReleaseError(f"cannot read package.version from {manifest_path}: {exc}") from exc
        if pinned_version != version:
            raise ReleaseError(
                f"{manifest_path.relative_to(ROOT)} package.version {pinned_version!r} "
                f"does not match Cargo.toml {version!r}"
            )
    return version


def validate_tag(tag: str) -> None:
    try:
        byte_length = len(tag.encode("ascii"))
    except UnicodeEncodeError as exc:
        raise ReleaseError("tag must contain ASCII characters only") from exc
    if byte_length > 32:
        raise ReleaseError(f"tag is {byte_length} ASCII bytes; maximum is 32")
    if TAG_PATTERN.fullmatch(tag) is None:
        raise ReleaseError(f"tag {tag!r} does not match the required vMAJOR.MINOR.PATCH[-suffix] format")
    expected = _cargo_version()
    actual = tag[1:]
    if actual != expected:
        raise ReleaseError(
            f"tag version {actual!r} does not match Cargo.toml package.version {expected!r}"
        )


def matrix_json() -> str:
    data = _load_runtimes()
    # Keep runtime metadata intact; GitHub Actions can use this object directly as a matrix.
    return json.dumps({"include": data["runtimes"]}, separators=(",", ":"))


def _hash_file(path: Path) -> str:
    digest = hashlib.sha256()
    try:
        with path.open("rb") as file:
            for block in iter(lambda: file.read(1024 * 1024), b""):
                digest.update(block)
    except OSError as exc:
        raise ReleaseError(f"cannot read {path}: {exc}") from exc
    return digest.hexdigest()


def _source_commit() -> str:
    configured = os.environ.get("GITHUB_SHA")
    if configured:
        return configured
    try:
        result = subprocess.run(
            ["git", "rev-parse", "HEAD"],
            cwd=ROOT,
            check=True,
            capture_output=True,
            text=True,
        )
    except (OSError, subprocess.CalledProcessError) as exc:
        raise ReleaseError(f"cannot determine source commit: {exc}") from exc
    commit = result.stdout.strip()
    if not commit:
        raise ReleaseError("git rev-parse HEAD returned an empty commit")
    return commit


def _sql_quote(value: str | Path) -> str:
    return str(value).replace("'", "''")


def _run_cli(cli_path: Path, sql: str, *, check: bool = True) -> subprocess.CompletedProcess[str]:
    try:
        result = subprocess.run(
            [
                str(cli_path),
                "-unsigned",
                "-no-stdin",
                "-csv",
                "-noheader",
                "-c",
                sql,
            ],
            cwd=ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            check=False,
        )
    except OSError as exc:
        raise ReleaseError(f"cannot execute DuckDB CLI {cli_path}: {exc}") from exc
    if check and result.returncode != 0:
        detail = (result.stderr or result.stdout).strip()
        raise ReleaseError(f"DuckDB CLI exited {result.returncode}: {detail}")
    return result


def _csv_rows(output: str) -> list[list[str]]:
    output = re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", output)
    output = "\n".join(
        line
        for line in output.splitlines()
        if not line.lstrip().startswith("WARNING:")
        and "'extension_directory' setting is deprecated" not in line
    )
    try:
        return list(csv.reader(io.StringIO(output)))
    except csv.Error as exc:
        raise ReleaseError(f"cannot parse DuckDB CLI CSV output: {exc}") from exc


_CAPABILITY_ARRAY_PATTERN = re.compile(
    r"pub\s+static\s+DELIVERED_CAPABILITIES\s*:\s*&\[Capability\]\s*=\s*&\[(.*?)\];",
    re.DOTALL,
)
_CAPABILITY_ENTRY_PATTERN = re.compile(
    r"(?:(?:#\[cfg\((?P<condition>.*?)\)\]\s*))?"
    r"Capability\s*\{(?P<body>[^{}]*)\}",
    re.DOTALL,
)
_CAPABILITY_FIELD_PATTERN = re.compile(
    r'\b(dataset|function_name|source)\s*:\s*(?:"([^"]+)"|([A-Z][A-Z0-9_]*))'
)
_STRING_CONST_PATTERN = re.compile(
    r'pub\s+const\s+([A-Z][A-Z0-9_]*)\s*:\s*&str\s*=\s*"([^"]+)"'
)


def _expected_capabilities() -> list[tuple[str, str, str]]:
    manifest_path = ROOT / "Cargo.toml"
    source_path = ROOT / "src" / "core.rs"
    try:
        manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
        source = source_path.read_text(encoding="utf-8")
    except (OSError, ValueError) as exc:
        raise ReleaseError(f"cannot read release capability configuration: {exc}") from exc

    default_features = set(manifest.get("features", {}).get("default", []))
    string_consts = dict(_STRING_CONST_PATTERN.findall(source))
    if "SUPPORTED_SOURCE" not in string_consts:
        raise ReleaseError("could not locate SUPPORTED_SOURCE in src/core.rs")

    blocks = _CAPABILITY_ARRAY_PATTERN.findall(source)
    if not blocks:
        raise ReleaseError("could not locate DELIVERED_CAPABILITIES in src/core.rs")

    capabilities: list[tuple[str, str, str]] = []
    for block in blocks:
        for entry in _CAPABILITY_ENTRY_PATTERN.finditer(block):
            condition = entry.group("condition")
            if condition is not None:
                feature = re.fullmatch(
                    r'\s*feature\s*=\s*"([^"]+)"\s*', condition
                )
                if feature is None:
                    raise ReleaseError(f"unsupported capability cfg condition: {condition!r}")
                if feature.group(1) not in default_features:
                    continue

            fields: dict[str, str] = {}
            for field, value, constant in _CAPABILITY_FIELD_PATTERN.findall(
                entry.group("body")
            ):
                if constant:
                    if constant not in string_consts:
                        raise ReleaseError(
                            f"unknown capability constant {constant!r} in src/core.rs"
                        )
                    fields[field] = string_consts[constant]
                else:
                    fields[field] = value
            missing = {"dataset", "function_name", "source"} - fields.keys()
            if missing:
                raise ReleaseError(
                    f"capability declaration is missing fields: {', '.join(sorted(missing))}"
                )
            capabilities.append(
                (fields["dataset"], fields["function_name"], fields["source"])
            )
    return capabilities


def _unique_capability_keys(capabilities: Sequence[tuple[str, str, str]]) -> bool:
    return all(len(capability) == 3 for capability in capabilities) and len(
        {(capability[0], capability[2]) for capability in capabilities}
    ) == len(capabilities)


def _capabilities_match(
    expected: Sequence[tuple[str, str, str]],
    actual: Sequence[tuple[str, str, str]],
) -> bool:
    return (
        _unique_capability_keys(expected)
        and _unique_capability_keys(actual)
        and sorted(expected) == sorted(actual)
    )


def _endpoint_sql(capability: tuple[str, str, str], *, invalid: bool = False) -> str:
    try:
        return SUPPORTED_ENDPOINTS[capability][1 if invalid else 0]
    except KeyError as exc:
        raise ReleaseError(
            f"registered data capability {capability!r} has no release smoke query"
        ) from exc


def smoke(
    *,
    duckdb_version: str,
    platform: str,
    cli_path: Path,
    extension_path: Path,
    output_verification: Path,
) -> dict[str, Any]:
    runtime = _runtime_by_pair(_load_runtimes()).get((duckdb_version, platform))
    if runtime is None:
        raise ReleaseError(f"unsupported DuckDB/platform combination {duckdb_version}/{platform}")
    cli_path = cli_path.resolve()
    extension_path = extension_path.resolve()
    if not cli_path.is_file() or not os.access(cli_path, os.X_OK):
        raise ReleaseError(f"DuckDB CLI is not an executable file: {cli_path}")
    if not extension_path.is_file():
        raise ReleaseError(f"extension binary does not exist: {extension_path}")

    actual_cli_sha256 = _hash_file(cli_path)
    gates: dict[str, dict[str, Any]] = {}
    verification: dict[str, Any] = {
        "schema_version": 1,
        "duckdb_version": duckdb_version,
        "platform": platform,
        "extension_sha256": _hash_file(extension_path),
        "duckdb_cli_sha256": actual_cli_sha256,
        "duckdb_cli_archive_sha256": os.environ.get("DUCKAKI_CLI_ARCHIVE_SHA256"),
        "glibc_max": os.environ.get("DUCKAKI_GLIBC_MAX"),
        "gates": gates,
    }
    expected_extension_version = (
        os.environ.get("DUCKAKI_RELEASE_TAG")
        or os.environ.get("EXTENSION_VERSION")
    )
    if expected_extension_version is None:
        version_file = ROOT / "configure" / "extension_version.txt"
        try:
            expected_extension_version = version_file.read_text(encoding="utf-8").strip()
        except OSError:
            expected_extension_version = None

    failure: Exception | None = None
    try:
        expected_cli_binary_sha256 = runtime["cli_binary_sha256"]
        cli_hash_ok = actual_cli_sha256 == expected_cli_binary_sha256
        gates["cli_binary_sha256"] = {
            "passed": cli_hash_ok,
            "expected": expected_cli_binary_sha256,
            "actual": actual_cli_sha256,
        }
        if not cli_hash_ok:
            raise ReleaseError(
                f"DuckDB CLI binary SHA256 {actual_cli_sha256!r} does not match pinned {expected_cli_binary_sha256!r}"
            )

        runtime_rows = _csv_rows(
            _run_cli(cli_path, "SELECT version(); PRAGMA platform;").stdout
        )
        actual_runtime = [row[0].strip() for row in runtime_rows if row]
        expected_runtime = [duckdb_version, platform]
        gates["cli_version_and_platform"] = {
            "passed": actual_runtime == expected_runtime,
            "expected": expected_runtime,
            "actual": actual_runtime,
        }
        if actual_runtime != expected_runtime:
            raise ReleaseError(
                f"DuckDB CLI reported {actual_runtime!r}; expected {expected_runtime!r}"
            )

        with tempfile.TemporaryDirectory(prefix="duckaki-release-smoke-") as tmp:
            extension_directory = Path(tmp) / "extensions"
            extension_directory.mkdir()
            load_prefix = f"SET extension_directory='{_sql_quote(extension_directory)}'; LOAD duckaki; "
            install_sql = (
                f"SET extension_directory='{_sql_quote(extension_directory)}'; "
                f"INSTALL '{_sql_quote(extension_path)}'; LOAD duckaki;"
            )
            install_result = _run_cli(cli_path, install_sql)
            gates["local_install_and_load"] = {
                "passed": True,
                "output": install_result.stdout.strip(),
            }

            extension_rows = _csv_rows(
                _run_cli(
                    cli_path,
                    load_prefix
                    + "SELECT extension_version FROM duckdb_extensions() "
                    "WHERE extension_name='duckaki';",
                ).stdout
            )
            actual_extension_versions = [row[0].strip() for row in extension_rows if row]
            version_ok = (
                len(actual_extension_versions) == 1
                and expected_extension_version is not None
                and actual_extension_versions[0] == expected_extension_version
            )
            verification["extension_version"] = (
                actual_extension_versions[0] if len(actual_extension_versions) == 1 else None
            )
            gates["extension_version"] = {
                "passed": version_ok,
                "expected": expected_extension_version,
                "actual": actual_extension_versions,
            }
            if not version_ok:
                raise ReleaseError(
                    "duckdb_extensions() extension_version does not match "
                    f"{expected_extension_version!r}: {actual_extension_versions!r}"
                )

            actual_capabilities = [
                tuple(value.strip() for value in row[:3])
                for row in _csv_rows(
                    _run_cli(
                        cli_path,
                        load_prefix
                        + "SELECT dataset, function_name, source FROM aki_datasets() "
                        + "ORDER BY dataset, function_name, source;",
                    ).stdout
                )
                if row
            ]
            expected_capabilities = sorted(_expected_capabilities())
            capabilities_ok = _capabilities_match(expected_capabilities, actual_capabilities)
            gates["registered_datasets"] = {
                "passed": capabilities_ok,
                "expected": [list(capability) for capability in expected_capabilities],
                "actual": [list(capability) for capability in actual_capabilities],
                "unique": _unique_capability_keys(actual_capabilities),
            }
            if not capabilities_ok:
                raise ReleaseError(
                    "aki_datasets() returned capabilities "
                    f"{actual_capabilities!r}; expected {expected_capabilities!r}"
                )

            external_results: dict[str, dict[str, Any]] = {}
            invalid_results: dict[str, dict[str, Any]] = {}
            for capability in actual_capabilities:
                label = "/".join(capability)
                external_sql = (
                    load_prefix
                    + "SET enable_external_access=false; "
                    + _endpoint_sql(capability)
                )
                external = _run_cli(cli_path, external_sql, check=False)
                external_text = f"{external.stdout}\n{external.stderr}"
                external_results[label] = {
                    "passed": (
                        external.returncode != 0
                        and "DUCKAKI_EXTERNAL_ACCESS_DISABLED" in external_text
                    ),
                    "returncode": external.returncode,
                    "error": external_text.strip(),
                }
                invalid = _run_cli(
                    cli_path,
                    load_prefix + _endpoint_sql(capability, invalid=True),
                    check=False,
                )
                invalid_text = f"{invalid.stdout}\n{invalid.stderr}"
                invalid_results[label] = {
                    "passed": (
                        invalid.returncode != 0
                        and "DUCKAKI_INVALID_ARGUMENT" in invalid_text
                    ),
                    "returncode": invalid.returncode,
                    "error": invalid_text.strip(),
                }
            gates["external_access_disabled"] = {
                "passed": bool(external_results)
                and all(item["passed"] for item in external_results.values()),
                "functions": external_results,
            }
            gates["invalid_arguments"] = {
                "passed": bool(invalid_results)
                and all(item["passed"] for item in invalid_results.values()),
                "functions": invalid_results,
            }
            if not gates["external_access_disabled"]["passed"]:
                raise ReleaseError("one or more data functions did not report DUCKAKI_EXTERNAL_ACCESS_DISABLED")
            if not gates["invalid_arguments"]["passed"]:
                raise ReleaseError("one or more data functions did not report DUCKAKI_INVALID_ARGUMENT")
    except (ReleaseError, OSError, subprocess.SubprocessError) as exc:
        failure = exc
        gates.setdefault("smoke", {"passed": False, "error": str(exc)})

    verification["passed"] = failure is None and all(
        item.get("passed", False) for item in gates.values()
    )
    output_verification.parent.mkdir(parents=True, exist_ok=True)
    output_verification.write_text(
        json.dumps(verification, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
    )
    if failure is not None:
        raise ReleaseError(f"smoke failed: {failure}") from failure
    if not verification["passed"]:
        raise ReleaseError("smoke failed; see verification JSON for gate results")
    return verification


def _tag_version(tag: str) -> str:
    try:
        tag.encode("ascii")
    except UnicodeEncodeError as exc:
        raise ReleaseError("tag must contain ASCII characters only") from exc
    if len(tag) > 32 or TAG_PATTERN.fullmatch(tag) is None:
        raise ReleaseError(f"invalid release tag {tag!r}")
    return tag


def _json_bytes(data: Any) -> bytes:
    return (json.dumps(data, indent=2, sort_keys=True) + "\n").encode("utf-8")


def _write_deterministic_zip(path: Path, files: dict[str, bytes]) -> None:
    with zipfile.ZipFile(
        path,
        mode="w",
        compression=zipfile.ZIP_DEFLATED,
        compresslevel=9,
    ) as archive:
        for name in sorted(files):
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            archive.writestr(info, files[name], compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)


def _write_deterministic_gzip(source: Path, destination: Path) -> None:
    with source.open("rb") as input_file, destination.open("wb") as output_file:
        with gzip.GzipFile(
            filename="",
            mode="wb",
            fileobj=output_file,
            compresslevel=9,
            mtime=0,
        ) as compressor:
            shutil.copyfileobj(input_file, compressor)


def package(
    *,
    tag: str,
    duckdb_version: str,
    platform: str,
    extension_path: Path,
    verification_path: Path,
    license_path: Path,
    output_dir: Path,
) -> tuple[Path, Path]:
    _tag_version(tag)
    runtime = _runtime_by_pair(_load_runtimes()).get((duckdb_version, platform))
    if runtime is None:
        raise ReleaseError(f"unsupported DuckDB/platform combination {duckdb_version}/{platform}")
    for label, path in (
        ("extension", extension_path),
        ("verification", verification_path),
        ("license", license_path),
    ):
        if not path.is_file():
            raise ReleaseError(f"{label} file does not exist: {path}")

    verification = _read_json(verification_path)
    if not _verification_passed(verification):
        raise ReleaseError("verification.json must pass all required verification gates")
    if verification.get("duckdb_version") != duckdb_version:
        raise ReleaseError("verification DuckDB version does not match package arguments")
    if verification.get("platform") != platform:
        raise ReleaseError("verification platform does not match package arguments")
    if verification.get("extension_version") not in (None, tag):
        raise ReleaseError("verification extension_version does not match package tag")
    if verification.get("duckdb_cli_sha256") != runtime["cli_binary_sha256"]:
        raise ReleaseError("verification duckdb_cli_sha256 does not match pinned CLI binary SHA256")
    archive_sha256 = verification.get("duckdb_cli_archive_sha256")
    if archive_sha256 is not None and archive_sha256 != runtime["cli_sha256"]:
        raise ReleaseError("verification duckdb_cli_archive_sha256 does not match pinned CLI archive SHA256")

    binary_sha256 = _hash_file(extension_path)
    if verification.get("extension_sha256") not in (None, binary_sha256):
        raise ReleaseError("verification extension_sha256 does not match extension binary")
    source_commit = _source_commit()
    manifest = {
        "extension": "duckaki",
        "extension_tag": tag,
        "source_commit": source_commit,
        "duckdb_version": duckdb_version,
        "platform": platform,
        "crate_version": runtime["crate_version"],
        "extension_sha256": binary_sha256,
        "signed": False,
    }
    verification = dict(verification)
    verification["extension_sha256"] = binary_sha256
    verification["extension_version"] = tag
    verification["extension_tag"] = tag
    verification["source_commit"] = source_commit

    base = f"duckaki-{tag}-duckdb-{duckdb_version}-{platform}"
    zip_path = output_dir / f"{base}.zip"
    gzip_path = output_dir / f"{base}.duckdb_extension.gz"
    manifest_path = output_dir / "manifest.json"
    for path in (zip_path, gzip_path, manifest_path):
        if path.exists():
            raise ReleaseError(f"refusing to overwrite existing release asset: {path}")
    output_dir.mkdir(parents=True, exist_ok=True)
    try:
        extension_bytes = extension_path.read_bytes()
        license_bytes = license_path.read_bytes()
    except OSError as exc:
        raise ReleaseError(f"cannot read package input: {exc}") from exc
    files = {
        "duckaki.duckdb_extension": extension_bytes,
        "manifest.json": _json_bytes(manifest),
        "verification.json": _json_bytes(verification),
        "LICENSE": license_bytes,
    }
    _write_deterministic_zip(zip_path, files)
    _write_deterministic_gzip(extension_path, gzip_path)
    manifest_path.write_bytes(_json_bytes(manifest))
    return zip_path, gzip_path


def _verification_passed(verification: Any) -> bool:
    if not isinstance(verification, dict) or verification.get("passed") is not True:
        return False
    gates = verification.get("gates")
    if not isinstance(gates, dict) or not REQUIRED_SMOKE_GATES.issubset(gates):
        return False
    for result in gates.values():
        if not isinstance(result, dict) or result.get("passed") is not True:
            return False
    return True


def assemble(*, artifacts_dir: Path, output_dir: Path) -> dict[str, Any]:
    runtimes = _runtime_by_pair(_load_runtimes())
    expected_tag = os.environ.get("DUCKAKI_RELEASE_TAG")
    expected_commit = os.environ.get("GITHUB_SHA") or _source_commit()
    if not artifacts_dir.is_dir():
        raise ReleaseError(f"artifacts directory does not exist: {artifacts_dir}")
    if output_dir.exists():
        raise ReleaseError(f"refusing to overwrite existing release output: {output_dir}")

    zip_paths = sorted(artifacts_dir.rglob("*.zip"))
    gzip_paths = sorted(artifacts_dir.rglob("*.duckdb_extension.gz"))
    combos: dict[tuple[str, str], dict[str, Any]] = {}
    used_gzip: set[Path] = set()
    extension_tag: str | None = None
    source_commit: str | None = None

    if not zip_paths:
        raise ReleaseError("no ZIP artifacts found")
    for zip_path in zip_paths:
        try:
            with zipfile.ZipFile(zip_path) as archive:
                names = archive.namelist()
                if len(names) != len(set(names)):
                    raise ReleaseError(f"ZIP contains duplicate filenames: {zip_path}")
                required = {
                    "duckaki.duckdb_extension",
                    "manifest.json",
                    "verification.json",
                    "LICENSE",
                }
                if set(names) != required:
                    raise ReleaseError(
                        f"ZIP {zip_path} has entries {sorted(names)!r}; expected {sorted(required)!r}"
                    )
                manifest = json.loads(archive.read("manifest.json"))
                verification = json.loads(archive.read("verification.json"))
                extension_bytes = archive.read("duckaki.duckdb_extension")
        except (OSError, zipfile.BadZipFile, KeyError, json.JSONDecodeError) as exc:
            raise ReleaseError(f"cannot inspect ZIP artifact {zip_path}: {exc}") from exc
        if not isinstance(manifest, dict):
            raise ReleaseError(f"ZIP manifest is not an object: {zip_path}")
        version = manifest.get("duckdb_version")
        platform = manifest.get("platform")
        pair = (version, platform)
        if pair not in runtimes:
            raise ReleaseError(f"unsupported combo in {zip_path.name}: {pair!r}")
        if pair in combos:
            raise ReleaseError(f"duplicate release combo: {version}/{platform}")
        runtime = runtimes[pair]
        if manifest.get("extension") != "duckaki":
            raise ReleaseError(f"wrong extension name in {zip_path.name}")
        if manifest.get("crate_version") != runtime["crate_version"]:
            raise ReleaseError(f"crate_version mismatch in {zip_path.name}")
        tag = manifest.get("extension_tag")
        commit = manifest.get("source_commit")
        if not isinstance(tag, str) or not isinstance(commit, str) or not commit:
            raise ReleaseError(f"manifest identity is incomplete in {zip_path.name}")
        _tag_version(tag)
        if expected_tag is not None and tag != expected_tag:
            raise ReleaseError(f"extension_tag mismatch: expected {expected_tag!r}, found {tag!r}")
        if extension_tag is None:
            extension_tag = tag
        elif tag != extension_tag:
            raise ReleaseError("extension_tag differs across release combinations")
        if source_commit is None:
            source_commit = commit
        elif commit != source_commit:
            raise ReleaseError("source_commit differs across release combinations")
        if commit != expected_commit:
            raise ReleaseError(
                f"source_commit {commit!r} does not match current source {expected_commit!r}"
            )
        expected_name = f"duckaki-{tag}-duckdb-{version}-{platform}.zip"
        if zip_path.name != expected_name:
            raise ReleaseError(f"unexpected ZIP filename {zip_path.name!r}; expected {expected_name!r}")

        extension_sha256 = hashlib.sha256(extension_bytes).hexdigest()
        if manifest.get("extension_sha256") != extension_sha256:
            raise ReleaseError(f"extension_sha256 mismatch in {zip_path.name}")
        if not _verification_passed(verification):
            raise ReleaseError(f"verification did not pass in {zip_path.name}")
        if verification.get("extension_sha256") != extension_sha256:
            raise ReleaseError(f"verification extension_sha256 mismatch in {zip_path.name}")
        if verification.get("duckdb_version") != version or verification.get("platform") != platform:
            raise ReleaseError(f"verification identity mismatch in {zip_path.name}")
        if verification.get("extension_version") not in (None, tag):
            raise ReleaseError(f"verification extension_version mismatch in {zip_path.name}")
        if verification.get("source_commit") not in (None, commit):
            raise ReleaseError(f"verification source_commit mismatch in {zip_path.name}")
        if verification.get("duckdb_cli_sha256") != runtime["cli_binary_sha256"]:
            raise ReleaseError(f"verification duckdb_cli_sha256 mismatch in {zip_path.name}")
        archive_sha256 = verification.get("duckdb_cli_archive_sha256")
        if archive_sha256 is not None and archive_sha256 != runtime["cli_sha256"]:
            raise ReleaseError(f"verification duckdb_cli_archive_sha256 mismatch in {zip_path.name}")

        gzip_name = f"duckaki-{tag}-duckdb-{version}-{platform}.duckdb_extension.gz"
        matching_gzip = [path for path in gzip_paths if path.name == gzip_name]
        if len(matching_gzip) != 1:
            raise ReleaseError(
                f"expected exactly one gzip artifact named {gzip_name}, found {len(matching_gzip)}"
            )
        gzip_path = matching_gzip[0]
        if gzip_path in used_gzip:
            raise ReleaseError(f"gzip artifact reused for multiple combos: {gzip_path}")
        used_gzip.add(gzip_path)
        try:
            with gzip_path.open("rb") as compressed:
                with gzip.GzipFile(fileobj=compressed, mode="rb") as uncompressed:
                    gzip_sha256 = hashlib.sha256()
                    for block in iter(lambda: uncompressed.read(1024 * 1024), b""):
                        gzip_sha256.update(block)
        except (OSError, EOFError) as exc:
            raise ReleaseError(f"invalid gzip artifact {gzip_path}: {exc}") from exc
        if gzip_sha256.hexdigest() != extension_sha256:
            raise ReleaseError(f"gzip contents do not match ZIP binary for {version}/{platform}")

        combos[pair] = {
            "manifest": manifest,
            "verification": verification,
            "zip_path": zip_path,
            "gzip_path": gzip_path,
        }

    expected_pairs = set(runtimes)
    found_pairs = set(combos)
    if found_pairs != expected_pairs:
        missing = sorted(expected_pairs - found_pairs)
        extra = sorted(found_pairs - expected_pairs)
        raise ReleaseError(f"release matrix incomplete (missing={missing}, extra={extra})")
    if len(gzip_paths) != len(expected_pairs) or used_gzip != set(gzip_paths):
        raise ReleaseError("gzip artifacts contain missing or duplicate release combinations")

    assert extension_tag is not None and source_commit is not None
    root_manifest = {
        "extension": "duckaki",
        "extension_tag": extension_tag,
        "source_commit": source_commit,
        "combinations": [
            combos[pair]["manifest"]
            for pair in sorted(combos)
        ],
    }

    output_parent = output_dir.parent
    output_parent.mkdir(parents=True, exist_ok=True)
    staging = Path(tempfile.mkdtemp(prefix=f".{output_dir.name}.", dir=output_parent))
    try:
        for pair in sorted(combos):
            combo = combos[pair]
            shutil.copyfile(combo["zip_path"], staging / combo["zip_path"].name)
            shutil.copyfile(combo["gzip_path"], staging / combo["gzip_path"].name)
        manifest_path = staging / "manifest.json"
        manifest_path.write_bytes(_json_bytes(root_manifest))

        checksum_files = sorted(path for path in staging.iterdir() if path.is_file())
        checksum_lines = [
            f"{_hash_file(path)}  {path.name}" for path in checksum_files
        ]
        (staging / "SHA256SUMS").write_text("\n".join(checksum_lines) + "\n", encoding="utf-8")
        os.replace(staging, output_dir)
    except Exception:
        shutil.rmtree(staging, ignore_errors=True)
        raise
    return root_manifest


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)

    tag_parser = subparsers.add_parser("validate-tag", help="validate a release tag against Cargo.toml")
    tag_parser.add_argument("tag")

    subparsers.add_parser("matrix", help="print the GitHub Actions build matrix")

    smoke_parser = subparsers.add_parser("smoke", help="run official DuckDB CLI release smoke gates")
    smoke_parser.add_argument("--duckdb-version", required=True)
    smoke_parser.add_argument("--platform", required=True)
    smoke_parser.add_argument("--cli-path", required=True, type=Path)
    smoke_parser.add_argument("--extension-path", required=True, type=Path)
    smoke_parser.add_argument("--output-verification", required=True, type=Path)

    package_parser = subparsers.add_parser("package", help="create a combo ZIP and deterministic gzip")
    package_parser.add_argument("--tag", required=True)
    package_parser.add_argument("--duckdb-version", required=True)
    package_parser.add_argument("--platform", required=True)
    package_parser.add_argument("--extension-path", required=True, type=Path)
    package_parser.add_argument("--verification-path", required=True, type=Path)
    package_parser.add_argument("--license-path", required=True, type=Path)
    package_parser.add_argument("--output-dir", required=True, type=Path)

    assemble_parser = subparsers.add_parser("assemble", help="validate and assemble the complete release")
    assemble_parser.add_argument("--artifacts-dir", required=True, type=Path)
    assemble_parser.add_argument("--output-dir", required=True, type=Path)
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        if args.command == "validate-tag":
            validate_tag(args.tag)
            print(f"valid release tag: {args.tag}")
        elif args.command == "matrix":
            print(matrix_json())
        elif args.command == "smoke":
            verification = smoke(
                duckdb_version=args.duckdb_version,
                platform=args.platform,
                cli_path=args.cli_path,
                extension_path=args.extension_path,
                output_verification=args.output_verification,
            )
            print(json.dumps(verification, sort_keys=True))
        elif args.command == "package":
            zip_path, gzip_path = package(
                tag=args.tag,
                duckdb_version=args.duckdb_version,
                platform=args.platform,
                extension_path=args.extension_path,
                verification_path=args.verification_path,
                license_path=args.license_path,
                output_dir=args.output_dir,
            )
            print(zip_path)
            print(gzip_path)
        elif args.command == "assemble":
            manifest = assemble(artifacts_dir=args.artifacts_dir, output_dir=args.output_dir)
            print(json.dumps(manifest, sort_keys=True))
        else:  # pragma: no cover - argparse enforces the command set.
            raise ReleaseError(f"unknown command: {args.command}")
    except (ReleaseError, OSError, json.JSONDecodeError) as exc:
        print(f"release_tools.py: error: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
