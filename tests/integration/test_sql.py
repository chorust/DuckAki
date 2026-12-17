# Derived in part from duckdb/extension-template-rs (commit abb7b2f3f954a47f90fc37a99cda3ce0618e6094)

import http.server
import json
import os
import socket
import socketserver
import sys
import threading
import time
import unittest
from datetime import date
from pathlib import Path
import duckdb

FIXTURES_DIR = Path(__file__).resolve().parent.parent / "fixtures"
G1_FIXTURE_PATH = FIXTURES_DIR / "g1-response.json"
TENCENT_FIXTURE_PATH = FIXTURES_DIR / "tencent_daily.json"
BLOCK_TRADES_FIXTURE_PATH = FIXTURES_DIR / "eastmoney_block_trades.json"

DEFAULT_EXT_PATH = (
    Path(__file__).resolve().parent.parent.parent
    / "build"
    / "test_support"
    / "duckaki.duckdb_extension"
)


class MockServer(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
    allow_reuse_address = True

    def __init__(self, server_address, RequestHandlerClass):
        super().__init__(server_address, RequestHandlerClass)
        self.request_count = 0
        self.last_path = None
        self.request_paths = []
        self.response_mode = "g1_normal"
        self.custom_body = None
        self.request_started = threading.Event()
        self.body_started = threading.Event()
        self.response_completed_at = None
        self.lock = threading.Lock()


class MockHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, format, *args):
        # Silence HTTP server logs during tests
        pass

    def do_GET(self):
        with self.server.lock:
            self.server.request_count += 1
            self.server.last_path = self.path
            self.server.request_paths.append(self.path)
            mode = self.server.response_mode
            custom_body = self.server.custom_body
        self.server.request_started.set()

        if mode in ("slow_body", "slow_drip"):
            if custom_body is None:
                with open(G1_FIXTURE_PATH, "rb") as f:
                    payload = f.read()
            elif isinstance(custom_body, str):
                payload = custom_body.encode("utf-8")
            else:
                payload = custom_body
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            try:
                self.server.body_started.set()
                if mode == "slow_body":
                    split = max(1, len(payload) // 2)
                    self.wfile.write(payload[:split])
                    self.wfile.flush()
                    time.sleep(0.2)
                    self.wfile.write(payload[split:])
                else:
                    for byte in payload:
                        self.wfile.write(bytes((byte,)))
                        self.wfile.flush()
                        time.sleep(0.03)
                self.server.response_completed_at = time.time()
            except BrokenPipeError:
                return
            return

        if mode == "adjustments":
            adj_fixture = json.loads((FIXTURES_DIR / "stock_daily_adjustments.json").read_text(encoding="utf-8"))
            if "fqt=1" in self.path:
                payload = json.dumps(adj_fixture["stock_qfq"]).encode("utf-8")
            elif "fqt=2" in self.path:
                payload = json.dumps(adj_fixture["stock_hfq"]).encode("utf-8")
            else:
                payload = json.dumps(adj_fixture["stock_none"]).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)
            return

        if mode == "clist":
            import urllib.parse
            parsed = urllib.parse.urlparse(self.path)
            qs = urllib.parse.parse_qs(parsed.query)
            pn = int(qs.get("pn", [1])[0])
            pages = custom_body if isinstance(custom_body, list) else []
            if 1 <= pn <= len(pages):
                page = pages[pn - 1]
                if isinstance(page, dict) and "__status__" in page:
                    if page.get("__delay_s__"):
                        time.sleep(float(page["__delay_s__"]))
                    status = int(page["__status__"])
                    raw = page.get("__raw__")
                    if raw is not None:
                        payload = raw.encode("utf-8") if isinstance(raw, str) else raw
                    else:
                        payload = json.dumps(page.get("__body__", {})).encode("utf-8")
                    self.send_response(status)
                    self.send_header("Content-Type", "application/json")
                    self.send_header("Content-Length", str(len(payload)))
                    self.end_headers()
                    try:
                        self.wfile.write(payload)
                    except BrokenPipeError:
                        return
                    return
                payload = json.dumps(page).encode("utf-8")
            else:
                payload = b'{"rc": 0, "data": {"total": 0, "diff": []}}'
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)
            return

        if mode == "block_fixture":
            import re
            import urllib.parse

            parsed = urllib.parse.urlparse(self.path)
            query = urllib.parse.parse_qs(parsed.query)
            filter_value = query.get("filter", [""])[0]
            start_match = re.search(r"TRADE_DATE>='(\d{4}-\d{2}-\d{2})'", filter_value)
            end_match = re.search(r"TRADE_DATE<='(\d{4}-\d{2}-\d{2})'", filter_value)
            scenario = custom_body
            response = None
            if start_match and end_match and isinstance(scenario, dict):
                window = f"{start_match.group(1)}/{end_match.group(1)}"
                response = scenario.get("response")
                if response is None:
                    response = scenario.get("responses_by_window", {}).get(window)
            if response is None:
                self.send_response(500)
                payload = b'{"error":"missing synthetic block-trade response"}'
            else:
                self.send_response(200)
                payload = json.dumps(response).encode("utf-8")
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            try:
                self.wfile.write(payload)
            except BrokenPipeError:
                return
            return

        if mode == "large_headers":
            self.send_response(200)
            self.send_header("X-Oversized", "x" * (32 * 1024))
            self.end_headers()
            return

        if mode == "hang":
            time.sleep(1.0)
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            with open(G1_FIXTURE_PATH, "rb") as f:
                self.wfile.write(f.read())
            return

        if mode == "500":
            self.send_response(500)
            self.send_header("Content-Type", "text/plain")
            self.end_headers()
            self.wfile.write(b"Internal Server Error")
            return
        if mode in ("403", "429"):
            self.send_response(int(mode))
            self.send_header("Content-Type", "text/plain")
            self.end_headers()
            self.wfile.write(b"Error status")
            return

        if mode == "302":
            self.send_response(302)
            self.send_header("Location", "/redirected")
            self.end_headers()
            return

        if mode == "truncated":
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"rc": 0, "data": {"code": "000001", "market": 0, "klines": ["2024-01-05,9.18,9.20')
            return

        if mode == "invalid_json":
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b"NOT_JSON_DATA{{{")
            return

        if mode == "empty_klines":
            payload = json.dumps({
                "rc": 0,
                "rt": 17,
                "svr": 2887138014,
                "lt": 2,
                "full": 0,
                "dlmkts": "",
                "data": {
                    "total": 0,
                    "code": "000001",
                    "market": 0,
                    "name": "平安银行",
                    "decimal": 2,
                    "dktotal": 8500,
                    "preKPrice": 9.18,
                    "klines": [],
                },
            }).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)
            return

        if mode == "large_body":
            # Generate body > 1 MiB (limit is 1048576)
            oversized = b"x" * (1024 * 1024 + 100)
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(oversized)))
            self.end_headers()
            self.wfile.write(oversized)
            return

        if mode == "custom" and custom_body is not None:
            if isinstance(custom_body, str):
                body_bytes = custom_body.encode("utf-8")
            else:
                body_bytes = custom_body
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body_bytes)))
            self.end_headers()
            self.wfile.write(body_bytes)
            return

        # Default: g1_normal
        with open(G1_FIXTURE_PATH, "rb") as f:
            data = f.read()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


class TestDuckAkiBase(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        ext_env = os.environ.get("DUCKAKI_EXTENSION_PATH")
        if ext_env and os.path.exists(ext_env):
            cls.ext_path = os.path.abspath(ext_env)
        elif DEFAULT_EXT_PATH.exists():
            cls.ext_path = str(DEFAULT_EXT_PATH.resolve())
        else:
            # Fallback to debug path
            fallback = (
                Path(__file__).resolve().parent.parent.parent
                / "build"
                / "debug"
                / "duckaki.duckdb_extension"
            )
            if fallback.exists():
                cls.ext_path = str(fallback.resolve())
            else:
                raise RuntimeError(
                    f"Extension binary not found at {DEFAULT_EXT_PATH} or {fallback}"
                )

        cls.server = MockServer(("127.0.0.1", 0), MockHandler)
        cls.server_port = cls.server.server_address[1]
        cls.server_thread = threading.Thread(target=cls.server.serve_forever)
        cls.server_thread.daemon = True
        cls.server_thread.start()

        # Set test endpoint environment variable for test-support feature
        cls.endpoint = f"http://127.0.0.1:{cls.server_port}/kline"
        os.environ["DUCKAKI_TEST_ENDPOINT"] = cls.endpoint

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()
        cls.server_thread.join(timeout=2.0)

    def setUp(self):
        with self.server.lock:
            self.server.request_count = 0
            self.server.last_path = None
            self.server.request_paths = []
            self.server.response_mode = "g1_normal"
            self.server.custom_body = None
            self.server.response_completed_at = None
            self.server.request_started.clear()
            self.server.body_started.clear()
        os.environ["DUCKAKI_TEST_ENDPOINT"] = self.endpoint
        os.environ["DUCKAKI_TEST_TIMEOUT_MS"] = "30000"

    def get_connection(self):
        con = duckdb.connect(config={"allow_unsigned_extensions": "true"})
        con.execute(f"LOAD '{self.ext_path}';")
        return con


class TestG1EngineSafety(TestDuckAkiBase):
    """G1 Engine Safety & Host Boundary verification tests."""

    def test_extension_load_and_datasets(self):
        """Extension loads and aki_datasets() works without network requests."""
        con = self.get_connection()
        res = con.execute(
            "SELECT * FROM aki_datasets() ORDER BY dataset, source;"
        ).fetchall()
        self.assertEqual(
            [(row[0], row[1], row[2]) for row in res],
            [
                ("stock_block_trades", "aki_stock_block_trades", "eastmoney"),
                ("stock_daily", "aki_stock_daily", "eastmoney"),
                ("stock_daily", "aki_stock_daily", "tencent"),
                ("stock_list", "aki_stock_list", "eastmoney"),
            ],
        )
        self.assertTrue(all(row[3] for row in res))
        self.assertEqual(self.server.request_count, 0)

    def test_zero_network_during_bind_phase(self):
        """Bind phase (DESCRIBE and PREPARE) executes with strictly zero network requests."""
        con = self.get_connection()
        describe_res = con.execute(
            "DESCRIBE SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
        ).fetchall()
        self.assertEqual(len(describe_res), 12)
        self.assertEqual(self.server.request_count, 0)

        con.execute(
            "PREPARE p_daily AS SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
        )
        self.assertEqual(self.server.request_count, 0)

    def test_external_access_disabled_blocks_network_call(self):
        """Setting enable_external_access=false blocks aki_stock_daily with DUCKAKI_EXTERNAL_ACCESS_DISABLED."""
        con = self.get_connection()
        con.execute("SET enable_external_access=false;")

        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
            ).fetchall()
        err_msg = str(ctx.exception)
        self.assertIn("DUCKAKI_EXTERNAL_ACCESS_DISABLED", err_msg)
        self.assertEqual(self.server.request_count, 0)

        # aki_datasets remains accessible even when external access is disabled
        datasets = con.execute("SELECT * FROM aki_datasets();").fetchall()
        self.assertIsInstance(datasets, list)
        self.assertEqual(self.server.request_count, 0)

    def test_external_access_disabled_blocks_all_fetching_entries(self):
        """All network-backed table functions fail before a request when external access is disabled."""
        con = self.get_connection()
        con.execute("SET enable_external_access=false;")
        queries = [
            "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');",
            "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='tencent');",
            "SELECT * FROM aki_stock_list(source='eastmoney');",
            "SELECT * FROM aki_stock_block_trades('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');",
        ]
        for query in queries:
            with self.subTest(query=query):
                with self.assertRaises(Exception) as ctx:
                    con.execute(query).fetchall()
                self.assertIn("DUCKAKI_EXTERNAL_ACCESS_DISABLED", str(ctx.exception))
        self.assertEqual(self.server.request_count, 0)
        self.assertEqual(con.execute("SELECT count(*) FROM aki_datasets();").fetchone()[0], 4)

    def test_prepare_then_disable_external_access_blocks_execution(self):
        """Prepared statement bound before disabling external access must be blocked at execution time."""
        con = self.get_connection()
        # Bind succeeds while external access is true
        con.execute(
            "PREPARE stmt_check AS SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
        )
        con.execute(
            "PREPARE block_stmt_check AS SELECT * FROM aki_stock_block_trades('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
        )
        self.assertEqual(self.server.request_count, 0)

        # Now disable external access prior to execute
        con.execute("SET enable_external_access=false;")

        for statement in ("EXECUTE stmt_check;", "EXECUTE block_stmt_check;"):
            with self.subTest(statement=statement):
                with self.assertRaises(Exception) as ctx:
                    con.execute(statement).fetchall()
                self.assertIn("DUCKAKI_EXTERNAL_ACCESS_DISABLED", str(ctx.exception))
        self.assertEqual(self.server.request_count, 0)

    def test_host_resilience_after_error(self):
        """Host connection remains fully usable after query failure."""
        con = self.get_connection()
        # Cause an invalid argument error
        with self.assertRaises(Exception):
            con.execute(
                "SELECT * FROM aki_stock_daily('UNKNOWN', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
            ).fetchall()

        # Subsequent query on the same connection succeeds cleanly
        res = con.execute("SELECT 100 + 23 AS answer;").fetchall()
        self.assertEqual(res, [(123,)])

    def test_callback_panic_is_sanitized_and_connection_survives(self):
        """A callback panic becomes a sanitized DuckAki error and the host remains usable."""
        con = self.get_connection()
        previous = os.environ.get("DUCKAKI_TEST_PANIC")
        os.environ["DUCKAKI_TEST_PANIC"] = "bind"
        try:
            with self.assertRaises(Exception) as ctx:
                con.execute("SELECT * FROM aki_datasets();").fetchall()
            message = str(ctx.exception)
            self.assertIn("DUCKAKI_INTERNAL: internal error occurred", message)
            self.assertNotIn("sensitive test panic payload", message)
        finally:
            if previous is None:
                os.environ.pop("DUCKAKI_TEST_PANIC", None)
            else:
                os.environ["DUCKAKI_TEST_PANIC"] = previous

        self.assertEqual(con.execute("SELECT 100 + 23;").fetchone()[0], 123)

    def test_in_flight_interrupt_covers_headers_body_and_output(self):
        """Cancellation fails while waiting for headers, reading a body, and consuming output."""
        scenarios = [
            ("hang", False, "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"),
            ("slow_body", True, "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"),
            (
                "g1_normal",
                False,
                "SELECT sum(i) FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney') d CROSS JOIN range(1000000000) r(i);",
            ),
        ]

        for mode, wait_for_body, query in scenarios:
            with self.subTest(mode=mode):
                self.server.response_mode = mode
                self.server.request_started.clear()
                self.server.body_started.clear()
                requests_before = self.server.request_count
                con = self.get_connection()
                error_holder = []

                def worker():
                    try:
                        con.execute(query).fetchall()
                    except Exception as error:
                        error_holder.append(error)

                thread = threading.Thread(target=worker)
                thread.start()
                self.assertTrue(self.server.request_started.wait(2.0))
                if wait_for_body:
                    self.assertTrue(self.server.body_started.wait(2.0))
                elif mode == "g1_normal":
                    time.sleep(0.1)

                con.interrupt()
                thread.join(timeout=4.0)
                self.assertFalse(thread.is_alive(), "Worker thread should terminate after interrupt")
                self.assertTrue(error_holder, "Query should fail after interrupt")
                self.assertTrue(
                    any("Interrupt" in str(error) or "INTERRUPT" in str(error) for error in error_holder),
                    error_holder,
                )
                self.assertEqual(self.server.request_count - requests_before, 1)

        con_new = self.get_connection()
        res = con_new.execute("SELECT 'still alive' AS status;").fetchall()
        self.assertEqual(res, [("still alive",)])


class TestUserStory1StockDaily(TestDuckAkiBase):
    """User Story 1: Daily K-line query & 12-column verification with synthetic fixture."""

    def test_synthetic_query_12_columns(self):
        """Execute aki_stock_daily against loopback server returning G1 fixture and verify 12 columns."""
        con = self.get_connection()
        query = (
            "SELECT symbol, trade_date, open, high, low, close, volume_shares, amount, "
            "currency, source, adjustment, fetched_at "
            "FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
        )
        rows = con.execute(query).fetchall()

        self.assertEqual(len(rows), 1)
        row = rows[0]
        self.assertEqual(row[0], "sz000001")
        self.assertEqual(row[1], date(2024, 1, 5))
        self.assertAlmostEqual(row[2], 9.18)   # open
        self.assertAlmostEqual(row[3], 9.25)   # high
        self.assertAlmostEqual(row[4], 9.15)   # low
        self.assertAlmostEqual(row[5], 9.20)   # close
        self.assertEqual(row[6], 1200)         # 12 hand * 100 = 1200 shares
        self.assertAlmostEqual(row[7], 12000.0)
        self.assertEqual(row[8], "CNY")
        self.assertEqual(row[9], "eastmoney")
        self.assertEqual(row[10], "none")
        self.assertIsNotNone(row[11])

        # Server received 1 request
        self.assertEqual(self.server.request_count, 1)
        self.assertIn("secid=0.000001", self.server.last_path)
        self.assertIn("beg=20240101", self.server.last_path)
        self.assertIn("end=20240105", self.server.last_path)

    def test_unconfirmed_volume_missing_marker_raises_source_data(self):
        """Unconfirmed volume/amount missing markers ('-') raise DUCKAKI_SOURCE_DATA rather than guessing."""
        fixture_unconfirmed = {
            "rc": 0,
            "rt": 17,
            "svr": 2887138014,
            "lt": 2,
            "full": 0,
            "dlmkts": "",
            "data": {
                "total": 1,
                "code": "000001",
                "market": 0,
                "name": "平安银行",
                "decimal": 2,
                "dktotal": 8500,
                "preKPrice": 9.18,
                "klines": [
                    "2024-01-05,9.18,9.20,9.25,9.15,-,-,1.09,0.22,0.02,0.01"
                ],
            },
        }
        self.server.response_mode = "custom"
        self.server.custom_body = json.dumps(fixture_unconfirmed)

        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT volume_shares, amount FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
            ).fetchall()
        self.assertIn("DUCKAKI_SOURCE_DATA", str(ctx.exception))
    def test_negative_fractional_volume_fails_as_source_data(self):
        """A negative fractional source volume cannot become a positive share count."""
        self.server.response_mode = "custom"
        self.server.custom_body = json.dumps(
            {
                "rc": 0,
                "data": {
                    "code": "000001",
                    "market": 0,
                    "klines": [
                        "2024-01-05,9.18,9.20,9.25,9.15,-0.5,12000.0,1.09,0.22,0.02,0.01"
                    ],
                },
            }
        )
        con = self.get_connection()

        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-10', source='eastmoney');"
            ).fetchall()
        self.assertIn("DUCKAKI_SOURCE_DATA", str(ctx.exception))
        self.assertEqual(self.server.request_count, 1)

    def test_out_of_range_bad_rows_and_duplicates_fail(self):
        """Range filtering cannot hide malformed data or duplicate dates."""
        cases = [
            ["2023-12-29,BROKEN,9.20,9.25,9.15,12,12000.0,1.09,0.22,0.02,0.01"],
            ["2023-12-29,9.18,9.20,9.25,9.15,-0.5,12000.0,1.09,0.22,0.02,0.01"],
            ["2023-12-29,9.18,9.20,9.25,9.15,12,BROKEN,1.09,0.22,0.02,0.01"],
            [
                "2023-12-29,9.18,9.20,9.25,9.15,12,12000.0,1.09,0.22,0.02,0.01",
                "2023-12-29,9.18,9.20,9.25,9.15,12,12000.0,1.09,0.22,0.02,0.01",
            ],
        ]
        con = self.get_connection()
        for klines in cases:
            self.server.response_mode = "custom"
            self.server.custom_body = json.dumps(
                {"rc": 0, "data": {"code": "000001", "market": 0, "klines": klines}}
            )
            with self.subTest(klines=klines):
                with self.assertRaises(Exception) as ctx:
                    con.execute(
                        "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-10', source='eastmoney');"
                    ).fetchall()
                self.assertIn("DUCKAKI_SOURCE_DATA", str(ctx.exception))
        self.assertEqual(self.server.request_count, 4)


    def test_empty_kline_returns_zero_rows(self):
        """Empty kline response yields 0 rows cleanly without error."""
        self.server.response_mode = "empty_klines"
        con = self.get_connection()
        rows = con.execute(
            "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
        ).fetchall()
        self.assertEqual(len(rows), 0)
    def test_stock_daily_4_days_fixture(self):
        """Verify 4-day fixture rows, OHLC, volume conversion, amount, and unified fetched_at."""
        fixture_path = FIXTURES_DIR / "stock_daily.json"
        with open(fixture_path, "r", encoding="utf-8") as f:
            self.server.custom_body = f.read()
        self.server.response_mode = "custom"

        con = self.get_connection()
        rows = con.execute(
            "SELECT symbol, trade_date, open, high, low, close, volume_shares, amount, currency, source, adjustment, fetched_at "
            "FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-07', source='eastmoney') "
            "ORDER BY trade_date ASC;"
        ).fetchall()

        self.assertEqual(len(rows), 4)

        expected_path = FIXTURES_DIR / "expected_daily.json"
        with open(expected_path, "r", encoding="utf-8") as f:
            expected_rows = json.load(f)
        schema = con.execute(
            "DESCRIBE SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-07', source='eastmoney');"
        ).fetchall()
        self.assertEqual(
            [(column[0], column[1]) for column in schema],
            [
                ("symbol", "VARCHAR"),
                ("trade_date", "DATE"),
                ("open", "DOUBLE"),
                ("high", "DOUBLE"),
                ("low", "DOUBLE"),
                ("close", "DOUBLE"),
                ("volume_shares", "BIGINT"),
                ("amount", "DOUBLE"),
                ("currency", "VARCHAR"),
                ("source", "VARCHAR"),
                ("adjustment", "VARCHAR"),
                ("fetched_at", "TIMESTAMP WITH TIME ZONE"),
            ],
        )

        first_fetched_at = rows[0][11]
        self.assertIsNotNone(first_fetched_at)
        for row, expected in zip(rows, expected_rows):
            self.assertEqual(row[0], expected["symbol"])
            self.assertEqual(row[1], date.fromisoformat(expected["trade_date"]))
            for index, column in enumerate(("open", "high", "low", "close"), start=2):
                self.assertAlmostEqual(row[index], expected[column])
            self.assertEqual(row[6], expected["volume_shares"])
            self.assertAlmostEqual(row[7], expected["amount"])
            self.assertEqual(row[8], expected["currency"])
            self.assertEqual(row[9], expected["source"])
            self.assertEqual(row[10], expected["adjustment"])
            self.assertEqual(row[11], first_fetched_at)

    def test_fetched_at_is_after_full_response(self):
        """The batch timestamp is assigned after the delayed response is complete."""
        self.server.response_mode = "slow_body"
        con = self.get_connection()
        row = con.execute(
            "SELECT fetched_at FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
        ).fetchone()

        self.assertIsNotNone(self.server.response_completed_at)
        self.assertGreaterEqual(row[0].timestamp(), self.server.response_completed_at)


    def test_date_filtering_subrange(self):
        """Verify query returns only requested subrange within upstream kline response."""
        fixture_path = FIXTURES_DIR / "stock_daily.json"
        with open(fixture_path, "r", encoding="utf-8") as f:
            self.server.custom_body = f.read()
        self.server.response_mode = "custom"

        con = self.get_connection()
        rows = con.execute(
            "SELECT trade_date FROM aki_stock_daily('sz000001', DATE '2024-01-03', DATE '2024-01-04', source='eastmoney') "
            "ORDER BY trade_date ASC;"
        ).fetchall()

        self.assertEqual(len(rows), 2)
        self.assertEqual(rows[0][0], date(2024, 1, 3))
        self.assertEqual(rows[1][0], date(2024, 1, 4))


class TestUserStory2ErrorClassification(TestDuckAkiBase):
    """User Story 2: SC-004 error taxonomy."""

    def test_invalid_argument_symbol(self):
        """Unsupported symbol returns DUCKAKI_INVALID_ARGUMENT."""
        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT * FROM aki_stock_daily('600519', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
            ).fetchall()
        self.assertIn("DUCKAKI_INVALID_ARGUMENT", str(ctx.exception))

    def test_invalid_argument_source(self):
        """Unsupported source returns DUCKAKI_INVALID_ARGUMENT."""
        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='unsupported');"
            ).fetchall()
        self.assertIn("DUCKAKI_INVALID_ARGUMENT", str(ctx.exception))

    def test_invalid_argument_inverted_dates(self):
        """Inverted dates return DUCKAKI_INVALID_ARGUMENT."""
        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-10', DATE '2024-01-05', source='eastmoney');"
            ).fetchall()
        self.assertIn("DUCKAKI_INVALID_ARGUMENT", str(ctx.exception))

    def test_limit_exceeded_date_range(self):
        """Date range > 366 days returns DUCKAKI_LIMIT_EXCEEDED."""
        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT * FROM aki_stock_daily('sz000001', DATE '2023-01-01', DATE '2024-02-01', source='eastmoney');"
            ).fetchall()
        self.assertIn("DUCKAKI_LIMIT_EXCEEDED", str(ctx.exception))
    def test_limit_exceeded_response_headers(self):
        """Response headers over 32 KiB use DUCKAKI_LIMIT_EXCEEDED."""
        self.server.response_mode = "large_headers"
        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
            ).fetchall()
        message = str(ctx.exception)
        self.assertIn("DUCKAKI_LIMIT_EXCEEDED", message)
        self.assertNotIn("DUCKAKI_SOURCE_ACCESS", message)

    def test_source_access_tls_failure(self):
        """A loopback plaintext response on an HTTPS endpoint fails during TLS."""
        listener = socket.socket()
        listener.bind(("127.0.0.1", 0))
        listener.listen(1)
        port = listener.getsockname()[1]

        def send_plaintext_to_tls_client():
            connection, _ = listener.accept()
            with connection:
                connection.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
            listener.close()

        server_thread = threading.Thread(target=send_plaintext_to_tls_client, daemon=True)
        server_thread.start()
        previous_endpoint = os.environ["DUCKAKI_TEST_ENDPOINT"]
        os.environ["DUCKAKI_TEST_ENDPOINT"] = f"https://127.0.0.1:{port}/kline"
        try:
            con = self.get_connection()
            with self.assertRaises(Exception) as ctx:
                con.execute(
                    "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
                ).fetchall()
            message = str(ctx.exception)
            self.assertIn("DUCKAKI_SOURCE_ACCESS", message)
            self.assertNotIn("DUCKAKI_SOURCE_DATA", message)
        finally:
            os.environ["DUCKAKI_TEST_ENDPOINT"] = previous_endpoint
            listener.close()
            server_thread.join(timeout=2.0)

    def test_slow_drip_respects_short_test_deadline(self):
        """A response that keeps sending bytes still respects the monotonic deadline."""
        self.server.response_mode = "slow_drip"
        os.environ["DUCKAKI_TEST_TIMEOUT_MS"] = "120"
        con = self.get_connection()
        started = time.perf_counter()
        try:
            with self.assertRaises(Exception) as ctx:
                con.execute(
                    "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
                ).fetchall()
            elapsed = time.perf_counter() - started
            self.assertIn("DUCKAKI_SOURCE_ACCESS", str(ctx.exception))
            self.assertLess(elapsed, 1.0)
            self.assertEqual(self.server.request_count, 1)
        finally:
            os.environ["DUCKAKI_TEST_TIMEOUT_MS"] = "30000"

    def test_source_access_http_500(self):
        """HTTP 500 from upstream returns DUCKAKI_SOURCE_ACCESS."""
        self.server.response_mode = "500"
        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
            ).fetchall()
        self.assertIn("DUCKAKI_SOURCE_ACCESS", str(ctx.exception))

    def test_source_data_invalid_json(self):
        """Invalid JSON from upstream returns DUCKAKI_SOURCE_DATA."""
        self.server.response_mode = "invalid_json"
        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
            ).fetchall()
        self.assertIn("DUCKAKI_SOURCE_DATA", str(ctx.exception))

    def test_limit_exceeded_body_size(self):
        """Body > 1 MiB returns DUCKAKI_LIMIT_EXCEEDED."""
        self.server.response_mode = "large_body"
        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
            ).fetchall()
        self.assertIn("DUCKAKI_LIMIT_EXCEEDED", str(ctx.exception))
    def test_source_access_http_403_and_no_retry(self):
        """HTTP 403 returns DUCKAKI_SOURCE_ACCESS with strictly 1 request (no retry)."""
        self.server.response_mode = "403"
        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
            ).fetchall()
        self.assertIn("DUCKAKI_SOURCE_ACCESS", str(ctx.exception))
        self.assertEqual(self.server.request_count, 1)

    def test_source_access_http_429(self):
        """HTTP 429 returns DUCKAKI_SOURCE_ACCESS."""
        self.server.response_mode = "429"
        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
            ).fetchall()
        self.assertIn("DUCKAKI_SOURCE_ACCESS", str(ctx.exception))

    def test_source_access_redirect_blocked(self):
        """HTTP 302 redirect is not followed and returns DUCKAKI_SOURCE_ACCESS."""
        self.server.response_mode = "302"
        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
            ).fetchall()
        self.assertIn("DUCKAKI_SOURCE_ACCESS", str(ctx.exception))

    def test_source_data_truncated(self):
        """Truncated upstream response returns DUCKAKI_SOURCE_DATA."""
        self.server.response_mode = "truncated"
        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute(
                "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
            ).fetchall()
        self.assertIn("DUCKAKI_SOURCE_DATA", str(ctx.exception))


class TestUserStory3Datasets(TestDuckAkiBase):
    """User Story 3: Offline capability catalog inspection."""

    def test_datasets_five_consecutive_runs_timing_and_zero_requests(self):
        """Query aki_datasets() 5 consecutive times, each < 2s, 0 network requests."""
        con = self.get_connection()
        timings = []
        for _ in range(5):
            t0 = time.perf_counter()
            rows = con.execute("SELECT dataset, function_name, source, description FROM aki_datasets();").fetchall()
            elapsed = time.perf_counter() - t0
            timings.append(elapsed)
            self.assertLess(elapsed, 2.0, f"Query took {elapsed}s >= 2.0s")
            capabilities = {(row[0], row[2]): row for row in rows}
            expected = {
                ("stock_block_trades", "eastmoney"),
                ("stock_daily", "eastmoney"),
                ("stock_daily", "tencent"),
                ("stock_list", "eastmoney"),
            }
            self.assertEqual(set(capabilities), expected)
            self.assertIn("qfq", capabilities[("stock_daily", "eastmoney")][3])
            self.assertIn("qfq", capabilities[("stock_daily", "tencent")][3])
            self.assertIn("退市", capabilities[("stock_list", "eastmoney")][3])
            self.assertIn("366", capabilities[("stock_block_trades", "eastmoney")][3])

        # Strictly 0 network requests
        self.assertEqual(self.server.request_count, 0)

    def test_datasets_works_with_external_access_disabled(self):
        """Catalog query succeeds even when enable_external_access=false."""
        con = self.get_connection()
        con.execute("SET enable_external_access=false;")
        rows = con.execute("SELECT * FROM aki_datasets();").fetchall()
        self.assertEqual(len(rows), 4)
        self.assertEqual(self.server.request_count, 0)


class TestEastmoneyBlockTrades(TestDuckAkiBase):
    """Loopback coverage for bounded Eastmoney block-trade queries."""

    @classmethod
    def setUpClass(cls):
        super().setUpClass()
        cls.previous_block_endpoint = os.environ.get(
            "DUCKAKI_TEST_BLOCK_TRADE_ENDPOINT"
        )
        os.environ["DUCKAKI_TEST_BLOCK_TRADE_ENDPOINT"] = (
            f"http://127.0.0.1:{cls.server_port}/block"
        )
        cls.block_fixtures = json.loads(
            BLOCK_TRADES_FIXTURE_PATH.read_text(encoding="utf-8")
        )

    @classmethod
    def tearDownClass(cls):
        try:
            super().tearDownClass()
        finally:
            if cls.previous_block_endpoint is None:
                os.environ.pop("DUCKAKI_TEST_BLOCK_TRADE_ENDPOINT", None)
            else:
                os.environ["DUCKAKI_TEST_BLOCK_TRADE_ENDPOINT"] = (
                    cls.previous_block_endpoint
                )

    def use_block_fixture(self, name):
        with self.server.lock:
            self.server.request_count = 0
            self.server.last_path = None
            self.server.request_paths = []
            self.server.response_mode = "block_fixture"
            self.server.custom_body = self.block_fixtures[name]
            self.server.request_started.clear()
            self.server.body_started.clear()

    def block_query(self, fixture_name):
        request = self.block_fixtures[fixture_name]["request"]
        return (
            "SELECT * FROM aki_stock_block_trades("
            f"'{request['symbol']}', DATE '{request['start_date']}', "
            f"DATE '{request['end_date']}', source='eastmoney')"
        )

    def assert_block_requests(self, symbol, expected_windows=None, bounds=None):
        import re
        import urllib.parse

        paths = self.server.request_paths
        self.assertEqual(self.server.request_count, len(paths))
        observed_windows = []
        market = "SH" if symbol.startswith("sh") else "SZ"
        identity = f'(SECUCODE="{symbol[2:]}.{market}")(SECURITY_TYPE_WEB="1")'
        required_columns = {
            "TRADE_DATE",
            "SECURITY_CODE",
            "SECUCODE",
            "SECURITY_TYPE_WEB",
            "DEAL_PRICE",
            "DEAL_VOLUME",
            "DEAL_AMT",
            "PREMIUM_RATIO",
            "BUYER_NAME",
            "SELLER_NAME",
        }

        for path in paths:
            parsed = urllib.parse.urlparse(path)
            query = urllib.parse.parse_qs(parsed.query)
            self.assertEqual(parsed.path, "/block")
            self.assertEqual(query.get("reportName"), ["RPT_DATA_BLOCKTRADE"])
            self.assertEqual(query.get("source"), ["WEB"])
            self.assertEqual(query.get("client"), ["WEB"])
            self.assertEqual(query.get("sortColumns"), ["TRADE_DATE,DAILY_RANK"])
            self.assertEqual(query.get("sortTypes"), ["1,1"])
            self.assertEqual(query.get("pageNumber"), ["1"])
            self.assertEqual(query.get("pageSize"), ["100"])
            self.assertTrue(required_columns.issubset(set(query["columns"][0].split(","))))

            filter_value = query["filter"][0]
            self.assertTrue(filter_value.startswith(identity), filter_value)
            start_match = re.search(
                r"TRADE_DATE>='(\d{4}-\d{2}-\d{2})'", filter_value
            )
            end_match = re.search(
                r"TRADE_DATE<='(\d{4}-\d{2}-\d{2})'", filter_value
            )
            self.assertIsNotNone(start_match, filter_value)
            self.assertIsNotNone(end_match, filter_value)
            start, end = start_match.group(1), end_match.group(1)
            self.assertLessEqual(start, end)
            if bounds is not None:
                self.assertGreaterEqual(start, bounds[0])
                self.assertLessEqual(end, bounds[1])
            observed_windows.append((start, end))

        if expected_windows is not None:
            self.assertEqual(observed_windows, expected_windows)

    def test_rows_units_nullable_fields_and_request_parameters(self):
        self.use_block_fixture("ordinary_one_page")
        con = self.get_connection()
        rows = con.execute(
            self.block_query("ordinary_one_page")
            + " ORDER BY trade_date, buyer_branch"
        ).fetchall()

        self.assertEqual(len(rows), 3)
        first = rows[0]
        self.assertEqual(first[0], "sz000001")
        self.assertEqual(first[1], date(2024, 1, 2))
        self.assertAlmostEqual(first[2], 10.01)
        self.assertEqual(first[3], 1001)
        self.assertAlmostEqual(first[4], 10020.01)
        self.assertAlmostEqual(first[5], -0.03)
        self.assertEqual(first[6], "Synthetic buyer North")
        self.assertEqual(first[7], "Synthetic seller West")
        self.assertEqual(first[8:10], ("CNY", "eastmoney"))
        self.assertIsNotNone(first[10])
        self.assertEqual(rows[-1][1], date(2024, 1, 5))
        self.assertIsNone(rows[-1][5])
        self.assertIsNone(rows[-1][6])
        self.assertIsNone(rows[-1][7])
        self.assertEqual(
            {row[10] for row in rows},
            {first[10]},
        )
        self.assert_block_requests(
            "sz000001",
            expected_windows=[("2024-01-02", "2024-01-05")],
        )

    def test_verified_empty_response_returns_zero_rows(self):
        self.use_block_fixture("verified_empty")
        con = self.get_connection()

        rows = con.execute(self.block_query("verified_empty")).fetchall()

        self.assertEqual(rows, [])
        self.assert_block_requests(
            "sz000001",
            expected_windows=[("2024-01-06", "2024-01-06")],
        )

    def test_split_result_validates_parent_and_child_counts(self):
        self.use_block_fixture("multi_page_parent")
        con = self.get_connection()

        rows = con.execute(self.block_query("multi_page_parent")).fetchall()

        self.assertEqual(len(rows), 101)
        self.assert_block_requests(
            "sz000001",
            expected_windows=[
                ("2024-01-02", "2024-01-03"),
                ("2024-01-02", "2024-01-02"),
                ("2024-01-03", "2024-01-03"),
            ],
        )

    def test_identical_projected_trades_keep_their_multiplicity(self):
        self.use_block_fixture("identical_projected_fields")
        con = self.get_connection()

        rows = con.execute(
            self.block_query("identical_projected_fields")
        ).fetchall()

        self.assertEqual(len(rows), 2)
        self.assertEqual(rows[0], rows[1])
        self.assert_block_requests(
            "sz000001",
            expected_windows=[("2024-01-04", "2024-01-04")],
        )

    def test_output_larger_than_one_vector_is_complete(self):
        fixture = self.block_fixtures["multi_vector_output"]
        request = fixture["request"]
        root_window = f"{request['start_date']}/{request['end_date']}"
        expected_count = fixture["responses_by_window"][root_window]["result"]["count"]
        self.use_block_fixture("multi_vector_output")
        con = self.get_connection()

        rows = con.execute(self.block_query("multi_vector_output")).fetchall()

        self.assertEqual(len(rows), expected_count)
        self.assertGreater(len(rows), 1024)
        self.assertEqual({row[9] for row in rows}, {"eastmoney"})
        self.assertEqual(len({row[10] for row in rows}), 1)
        self.assert_block_requests(
            "sz000001",
            bounds=("2024-01-01", "2024-01-21"),
        )

    def test_bad_responses_fail_atomically_with_source_categories(self):
        cases = (
            ("malformed_empty_marker", "DUCKAKI_SOURCE_DATA", 1),
            ("out_of_window_record", "DUCKAKI_SOURCE_DATA", 1),
            ("page_metadata_contradiction", "DUCKAKI_SOURCE_DATA", 1),
            ("child_count_drift", "DUCKAKI_SOURCE_DATA", 3),
            ("one_day_over_page", "DUCKAKI_LIMIT_EXCEEDED", 1),
        )
        con = self.get_connection()

        for fixture_name, expected_error, expected_requests in cases:
            with self.subTest(fixture=fixture_name):
                self.use_block_fixture(fixture_name)
                returned_rows = []
                caught = None
                try:
                    cursor = con.execute(self.block_query(fixture_name))
                    while True:
                        batch = cursor.fetchmany(32)
                        if not batch:
                            break
                        returned_rows.extend(batch)
                except Exception as error:
                    caught = error

                self.assertIsNotNone(caught, fixture_name)
                self.assertIn(expected_error, str(caught))
                self.assertEqual(returned_rows, [])
                self.assertEqual(self.server.request_count, expected_requests)
                self.assertEqual(
                    self.server.request_count,
                    len(self.server.request_paths),
                )
                request = self.block_fixtures[fixture_name]["request"]
                expected_windows = [(request["start_date"], request["end_date"])]
                if fixture_name == "child_count_drift":
                    expected_windows.extend(
                        [
                            ("2024-01-02", "2024-01-02"),
                            ("2024-01-03", "2024-01-03"),
                        ]
                    )
                self.assert_block_requests(
                    request["symbol"],
                    expected_windows=expected_windows,
                )

    def test_describe_and_explain_do_not_fetch_block_trades(self):
        con = self.get_connection()
        query = (
            "SELECT * FROM aki_stock_block_trades("
            "'sz000001', DATE '2024-01-02', DATE '2024-01-05', "
            "source='eastmoney')"
        )

        con.execute(f"DESCRIBE {query}").fetchall()
        con.execute(f"EXPLAIN {query}").fetchall()

        self.assertEqual(self.server.request_count, 0)

    def test_interrupt_during_response_returns_no_partial_rows(self):
        self.use_block_fixture("ordinary_one_page")
        self.server.response_mode = "slow_body"
        self.server.custom_body = json.dumps(
            self.block_fixtures["ordinary_one_page"]["response"]
        )
        con = self.get_connection()
        returned_rows = []
        errors = []
        query = self.block_query("ordinary_one_page")

        def consume_query():
            try:
                cursor = con.execute(query)
                while True:
                    batch = cursor.fetchmany(32)
                    if not batch:
                        break
                    returned_rows.extend(batch)
            except Exception as error:
                errors.append(error)

        thread = threading.Thread(target=consume_query)
        thread.start()
        self.assertTrue(self.server.request_started.wait(2.0))
        self.assertTrue(self.server.body_started.wait(2.0))
        con.interrupt()
        thread.join(timeout=4.0)

        self.assertFalse(thread.is_alive(), "block-trade query should stop after interrupt")
        self.assertTrue(errors, "block-trade query should fail after interrupt")
        self.assertTrue(
            any("Interrupt" in str(error) or "INTERRUPT" in str(error) for error in errors),
            errors,
        )
        self.assertEqual(returned_rows, [])
        self.assertEqual(self.server.request_count, 1)

    def test_block_trades_join_to_eastmoney_daily_bars(self):
        self.use_block_fixture("ordinary_one_page")
        con = self.get_connection()
        con.execute(
            "CREATE TEMP TABLE block_sample AS "
            + self.block_query("ordinary_one_page")
        )
        self.assert_block_requests(
            "sz000001",
            expected_windows=[("2024-01-02", "2024-01-05")],
        )

        self.server.response_mode = "custom"
        self.server.custom_body = (FIXTURES_DIR / "stock_daily.json").read_text(
            encoding="utf-8"
        )
        con.execute(
            "CREATE TEMP TABLE daily_sample AS SELECT * FROM aki_stock_daily("
            "'sz000001', DATE '2024-01-02', DATE '2024-01-05', "
            "source='eastmoney')"
        )
        joined = con.execute(
            "SELECT count(*), count(d.trade_date) "
            "FROM block_sample b LEFT JOIN daily_sample d "
            "USING (symbol, trade_date)"
        ).fetchone()

        self.assertEqual(joined, (3, 3))
        self.assertEqual(self.server.request_count, 2)
        self.assertEqual(
            [path.partition("?")[0] for path in self.server.request_paths],
            ["/block", "/kline"],
        )


class TestUserStory4SQLComposition(TestDuckAkiBase):
    """User Story 4: SQL composition with JOIN, aggregation, and CTEs."""

    def test_join_with_watchlist(self):
        """JOIN the complete known fixture against a local watchlist."""
        fixture_path = FIXTURES_DIR / "stock_daily.json"
        self.server.custom_body = fixture_path.read_text(encoding="utf-8")
        self.server.response_mode = "custom"
        con = self.get_connection()
        con.execute("CREATE TEMP TABLE watchlist (symbol VARCHAR, target_price DOUBLE);")
        con.execute("INSERT INTO watchlist VALUES ('sz000001', 10.0);")

        rows = con.execute(
            "SELECT w.symbol, d.trade_date, d.close, w.target_price, (w.target_price - d.close) AS gap "
            "FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney') d "
            "JOIN watchlist w ON d.symbol = w.symbol ORDER BY d.trade_date;"
        ).fetchall()

        expected_dates = [date(2024, 1, 2), date(2024, 1, 3), date(2024, 1, 4), date(2024, 1, 5)]
        expected_closes = [9.15, 9.18, 9.10, 9.25]
        expected_gaps = [0.85, 0.82, 0.90, 0.75]
        self.assertEqual(len(rows), 4)
        for row, trade_date, close, gap in zip(rows, expected_dates, expected_closes, expected_gaps):
            self.assertEqual(row[0], "sz000001")
            self.assertEqual(row[1], trade_date)
            self.assertAlmostEqual(row[2], close)
            self.assertAlmostEqual(row[3], 10.0)
            self.assertAlmostEqual(row[4], gap)

    def test_aggregation_and_window(self):
        """Monthly aggregation matches the four-row known fixture."""
        self.server.custom_body = (FIXTURES_DIR / "stock_daily.json").read_text(encoding="utf-8")
        self.server.response_mode = "custom"
        con = self.get_connection()
        rows = con.execute(
            "SELECT symbol, date_trunc('month', trade_date)::DATE AS month, currency, "
            "avg(close), max(high), sum(amount) "
            "FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney') "
            "GROUP BY symbol, month, currency;"
        ).fetchall()

        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0][0], "sz000001")
        self.assertEqual(rows[0][1], date(2024, 1, 1))
        self.assertEqual(rows[0][2], "CNY")
        self.assertAlmostEqual(rows[0][3], 9.17)
        self.assertAlmostEqual(rows[0][4], 9.28)
        self.assertAlmostEqual(rows[0][5], 106400001.45)

    def test_ctas_snapshot_offline_repeated_queries(self):
        """A known CTAS snapshot supports three offline reads without another request."""
        self.server.custom_body = (FIXTURES_DIR / "stock_daily.json").read_text(encoding="utf-8")
        self.server.response_mode = "custom"
        con = self.get_connection()
        con.execute(
            "CREATE TEMP TABLE daily_temp AS "
            "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
        )
        self.assertEqual(self.server.request_count, 1)
        self.server.response_mode = "500"

        for _ in range(3):
            rows = con.execute(
                "SELECT count(*), avg(close), sum(amount) FROM daily_temp;"
            ).fetchall()
            self.assertEqual(rows[0][0], 4)
            self.assertAlmostEqual(rows[0][1], 9.17)
            self.assertAlmostEqual(rows[0][2], 106400001.45)

        self.assertEqual(self.server.request_count, 1)



    def test_read_only_query_does_not_create_tables_or_cache(self):
        """Executing aki_stock_daily creates zero tables or cache objects in DuckDB catalog."""
        con = self.get_connection()
        tables_before = con.execute(
            "SELECT table_name FROM information_schema.tables WHERE table_schema NOT IN ('pg_catalog', 'information_schema');"
        ).fetchall()

        # Execute read
        con.execute(
            "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
        ).fetchall()

        tables_after = con.execute(
            "SELECT table_name FROM information_schema.tables WHERE table_schema NOT IN ('pg_catalog', 'information_schema');"
        ).fetchall()
        self.assertEqual(tables_before, tables_after)


class TestUserStory5Persistence(TestDuckAkiBase):
    """User Story 5: CTAS, Parquet export, and persistence."""

    def test_ctas_and_parquet_export(self):
        import tempfile

        fixture_body = (FIXTURES_DIR / "stock_daily.json").read_text(encoding="utf-8")
        expected_rows = json.loads((FIXTURES_DIR / "expected_daily.json").read_text(encoding="utf-8"))
        expected_schema = [
            ("symbol", "VARCHAR"),
            ("trade_date", "DATE"),
            ("open", "DOUBLE"),
            ("high", "DOUBLE"),
            ("low", "DOUBLE"),
            ("close", "DOUBLE"),
            ("volume_shares", "BIGINT"),
            ("amount", "DOUBLE"),
            ("currency", "VARCHAR"),
            ("source", "VARCHAR"),
            ("adjustment", "VARCHAR"),
            ("fetched_at", "TIMESTAMP WITH TIME ZONE"),
        ]

        with tempfile.TemporaryDirectory() as td:
            db_path = os.path.join(td, "test_persistent.db")
            parquet_path = os.path.join(td, "stock_daily.parquet")
            self.server.custom_body = fixture_body
            self.server.response_mode = "custom"

            con = duckdb.connect(db_path, config={"allow_unsigned_extensions": "true"})
            con.execute(f"LOAD '{self.ext_path}';")
            con.execute(
                "CREATE TABLE stock_archive AS "
                "SELECT symbol, trade_date, open, high, low, close, "
                "CASE WHEN trade_date = DATE '2024-01-03' THEN NULL ELSE volume_shares END AS volume_shares, "
                "CASE WHEN trade_date = DATE '2024-01-03' THEN NULL ELSE amount END AS amount, "
                "currency, source, adjustment, fetched_at "
                "FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
            )
            baseline_rows = con.execute(
                "SELECT * FROM stock_archive ORDER BY trade_date;"
            ).fetchall()
            self.assertEqual(len(baseline_rows), 4)
            table_schema = con.execute("DESCRIBE stock_archive;").fetchall()
            self.assertEqual([(column[0], column[1]) for column in table_schema], expected_schema)

            first_fetched_at = baseline_rows[0][11]
            for row, expected in zip(baseline_rows, expected_rows):
                expected_date = date.fromisoformat(expected["trade_date"])
                self.assertEqual(row[0], expected["symbol"])
                self.assertEqual(row[1], expected_date)
                for index, column in enumerate(("open", "high", "low", "close"), start=2):
                    self.assertAlmostEqual(row[index], expected[column])
                if expected_date == date(2024, 1, 3):
                    self.assertIsNone(row[6])
                    self.assertIsNone(row[7])
                else:
                    self.assertEqual(row[6], expected["volume_shares"])
                    self.assertAlmostEqual(row[7], expected["amount"])
                self.assertEqual(row[8], expected["currency"])
                self.assertEqual(row[9], expected["source"])
                self.assertEqual(row[10], expected["adjustment"])
                self.assertEqual(row[11], first_fetched_at)

            con.execute(f"COPY stock_archive TO '{parquet_path}' (FORMAT PARQUET);")
            con.close()

            # A later upstream revision must not mutate either saved representation.
            revised_payload = json.loads(fixture_body)
            revised_fields = revised_payload["data"]["klines"][0].split(",")
            revised_fields[2] = "8.88"
            revised_fields[5] = "99999"
            revised_fields[6] = "123456.78"
            revised_payload["data"]["klines"][0] = ",".join(revised_fields)
            self.server.custom_body = json.dumps(revised_payload)
            revision_con = self.get_connection()
            revised_row = revision_con.execute(
                "SELECT trade_date, close, volume_shares, amount "
                "FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney') "
                "WHERE trade_date = DATE '2024-01-02';"
            ).fetchone()
            self.assertEqual(revised_row[0], date(2024, 1, 2))
            self.assertAlmostEqual(revised_row[1], 8.88)
            self.assertEqual(revised_row[2], 9999900)
            self.assertAlmostEqual(revised_row[3], 123456.78)
            revision_con.close()
            self.assertEqual(self.server.request_count, 2)

            offline = duckdb.connect(db_path, config={"allow_unsigned_extensions": "true"})
            offline.execute("SET enable_external_access=false;")
            archived_rows = offline.execute(
                "SELECT * FROM stock_archive ORDER BY trade_date;"
            ).fetchall()
            archived_schema = offline.execute("DESCRIBE stock_archive;").fetchall()
            self.assertEqual(archived_rows, baseline_rows)
            self.assertEqual([(column[0], column[1]) for column in archived_schema], expected_schema)
            offline.close()

            parquet = duckdb.connect(config={"allow_unsigned_extensions": "true"})
            # The local Parquet file needs DuckDB filesystem access; this session does not load DuckAki.
            parquet_rows = parquet.execute(
                f"SELECT * FROM read_parquet('{parquet_path}') ORDER BY trade_date;"
            ).fetchall()
            parquet_schema = parquet.execute(
                f"DESCRIBE SELECT * FROM read_parquet('{parquet_path}');"
            ).fetchall()
            self.assertEqual(parquet_rows, baseline_rows)
            self.assertEqual([(column[0], column[1]) for column in parquet_schema], expected_schema)
            parquet.close()
            self.assertEqual(self.server.request_count, 2)

    def test_ctas_fail_if_exists_and_replace(self):
        """Verify DuckDB standard overwrite and fail-if-exists semantics on CTAS."""
        self.server.custom_body = (FIXTURES_DIR / "stock_daily.json").read_text(encoding="utf-8")
        self.server.response_mode = "custom"
        con = self.get_connection()
        con.execute(
            "CREATE TEMP TABLE target_tbl AS "
            "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
        )

        con.execute(
            "UPDATE target_tbl SET close = 42.0 WHERE trade_date = DATE '2024-01-02';"
        )
        # Repeat CTAS without OR REPLACE must fail
        with self.assertRaises(Exception) as ctx:
            con.execute(
                "CREATE TEMP TABLE target_tbl AS "
                "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
            )
        self.assertIn("already exists", str(ctx.exception).lower())
        stored_close = con.execute(
            "SELECT close FROM target_tbl WHERE trade_date = DATE '2024-01-02';"
        ).fetchone()[0]
        self.assertEqual(stored_close, 42.0)
        self.assertEqual(self.server.request_count, 1)

        # CTAS with OR REPLACE succeeds
        con.execute(
            "CREATE OR REPLACE TEMP TABLE target_tbl AS "
            "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');"
        )
        count = con.execute("SELECT count(*) FROM target_tbl;").fetchone()[0]
        self.assertEqual(count, 4)
        self.assertEqual(self.server.request_count, 2)



class TestUserStory3Adjustments(TestDuckAkiBase):
    """User Story 3: Stock daily adjustment parameter verification."""

    def test_default_adjust_equals_none(self):
        """Omitting adjust parameter produces identical result to explicit adjust='none'."""
        self.server.response_mode = "adjustments"
        con = self.get_connection()
        res_default = con.execute(
            "SELECT symbol, trade_date, open, close, volume_shares, amount, adjustment "
            "FROM aki_stock_daily('sz000001', DATE '2024-06-13', DATE '2024-06-17', source='eastmoney');"
        ).fetchall()
        res_none = con.execute(
            "SELECT symbol, trade_date, open, close, volume_shares, amount, adjustment "
            "FROM aki_stock_daily('sz000001', DATE '2024-06-13', DATE '2024-06-17', source='eastmoney', adjust='none');"
        ).fetchall()
        self.assertEqual(res_default, res_none)
        self.assertEqual(len(res_default), 3)
        for row in res_default:
            self.assertEqual(row[6], "none")

    def test_three_adjustments_volume_and_amount_invariance(self):
        """Synthetic fixtures keep volume, amount and dates invariant across all adjustments."""
        self.server.response_mode = "adjustments"
        con = self.get_connection()
        rows_none = con.execute(
            "SELECT trade_date, open, close, volume_shares, amount, adjustment "
            "FROM aki_stock_daily('sz000001', DATE '2024-06-13', DATE '2024-06-17', source='eastmoney', adjust='none') "
            "ORDER BY trade_date;"
        ).fetchall()
        rows_qfq = con.execute(
            "SELECT trade_date, open, close, volume_shares, amount, adjustment "
            "FROM aki_stock_daily('sz000001', DATE '2024-06-13', DATE '2024-06-17', source='eastmoney', adjust='qfq') "
            "ORDER BY trade_date;"
        ).fetchall()
        rows_hfq = con.execute(
            "SELECT trade_date, open, close, volume_shares, amount, adjustment "
            "FROM aki_stock_daily('sz000001', DATE '2024-06-13', DATE '2024-06-17', source='eastmoney', adjust='hfq') "
            "ORDER BY trade_date;"
        ).fetchall()

        self.assertEqual(len(rows_none), 3)
        self.assertEqual(len(rows_qfq), 3)
        self.assertEqual(len(rows_hfq), 3)

        for rn, rq, rh in zip(rows_none, rows_qfq, rows_hfq):
            # Dates identical
            self.assertEqual(rn[0], rq[0])
            self.assertEqual(rn[0], rh[0])
            # Volume and amount identical across all 3
            self.assertEqual(rn[3], rq[3])
            self.assertEqual(rn[3], rh[3])
            self.assertAlmostEqual(rn[4], rq[4])
            self.assertAlmostEqual(rn[4], rh[4])
            # Adjustments match labels
            self.assertEqual(rn[5], "none")
            self.assertEqual(rq[5], "qfq")
            self.assertEqual(rh[5], "hfq")
            # Prices differ on ex-dividend dates
            self.assertNotEqual(rn[1], rq[1])
            self.assertNotEqual(rn[1], rh[1])

    def test_qfq_negative_prices_accepted(self):
        """A synthetic qfq response with finite negative prices is parsed without error."""
        adj_fixture = json.loads((FIXTURES_DIR / "stock_daily_adjustments.json").read_text(encoding="utf-8"))
        self.server.custom_body = json.dumps(adj_fixture["stock_qfq_negative"])
        self.server.response_mode = "custom"
        con = self.get_connection()
        rows = con.execute(
            "SELECT trade_date, open, close, adjustment "
            "FROM aki_stock_daily('sz000001', DATE '1991-04-01', DATE '1991-04-05', source='eastmoney', adjust='qfq') "
            "ORDER BY trade_date;"
        ).fetchall()
        self.assertEqual(len(rows), 2)
        self.assertTrue(rows[0][1] < 0.0)
        self.assertTrue(rows[0][2] < 0.0)
        self.assertEqual(rows[0][3], "qfq")

    def test_invalid_adjust_values_rejected_zero_network(self):
        """Invalid and NULL adjust values fail during bind listing allowed values with zero requests."""
        con = self.get_connection()
        invalid_adjusts = ["QFQ", "HFQ", "NONE", "adjusted", "", "unknown"]
        for bad_adj in invalid_adjusts:
            with self.subTest(adjust=bad_adj):
                with self.assertRaises(Exception) as ctx:
                    con.execute(
                        f"SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney', adjust='{bad_adj}');"
                    ).fetchall()
                msg = str(ctx.exception)
                self.assertIn("DUCKAKI_INVALID_ARGUMENT", msg)
                for allowed in ("none", "qfq", "hfq"):
                    self.assertIn(allowed, msg)
        with self.subTest(adjust=None):
            with self.assertRaises(Exception) as ctx:
                con.execute(
                    "SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney', adjust=NULL);"
                ).fetchall()
            msg = str(ctx.exception)
            self.assertIn("DUCKAKI_INVALID_ARGUMENT", msg)
            for allowed in ("none", "qfq", "hfq"):
                self.assertIn(allowed, msg)
        self.assertEqual(self.server.request_count, 0)


class TestUserStory4StockList(TestDuckAkiBase):
    """User Story 4: Stock listing multi-page pagination and segment validation."""

    def test_stock_list_multi_page_paging_and_symbol_filtering(self):
        """Multi-page clist fetch collects listings, filters non-stock segments, and preserves names."""
        fixture = json.loads((FIXTURES_DIR / "stock_list_pages.json").read_text(encoding="utf-8"))
        self.server.response_mode = "clist"
        self.server.custom_body = fixture["multi_page_success"]

        con = self.get_connection()
        rows = con.execute(
            "SELECT symbol, name, exchange, source, fetched_at FROM aki_stock_list(source='eastmoney') ORDER BY symbol;"
        ).fetchall()

        # 102 total items across 2 pages: 810001 (bond) and 832317 (deprecated BJ) filtered out -> 100 stock items remain
        self.assertEqual(len(rows), 100)
        symbols = [r[0] for r in rows]
        self.assertIn("bj920992", symbols)
        self.assertIn("sh600519", symbols)
        self.assertIn("sh688981", symbols)
        self.assertIn("sz300750", symbols)
        self.assertIn("sz000001", symbols)
        self.assertNotIn("sz810001", symbols)
        self.assertNotIn("bj832317", symbols)
        names = {r[0]: r[1] for r in rows}
        self.assertEqual(names["bj920992"], "*ST广道")    # name with special prefix preserved
        exchanges = {r[0]: r[2] for r in rows}
        self.assertEqual(exchanges["sh600519"], "sh")
        self.assertEqual(exchanges["sz000001"], "sz")
        self.assertEqual(exchanges["bj920992"], "bj")
        self.assertEqual(self.server.request_count, 2)

    def test_stock_list_crosses_vector_batch_boundary(self):
        """A 2,100-row list is emitted across DuckDB's 2,048-row vector boundary."""
        segments = [
            ("sz", "000"), ("sz", "001"), ("sz", "002"), ("sz", "003"),
            ("sz", "300"), ("sz", "301"), ("sz", "302"),
            ("sh", "600"), ("sh", "601"), ("sh", "603"), ("sh", "605"),
            ("sh", "688"), ("sh", "689"), ("bj", "920"),
        ]
        counts = {segment: 0 for segment in segments}
        rows = []
        for index in range(2100):
            exchange, prefix = segments[index % len(segments)]
            counts[(exchange, prefix)] += 1
            suffix = counts[(exchange, prefix)]
            rows.append({
                "f12": f"{prefix}{suffix:03d}",
                "f13": 1 if exchange == "sh" else 0,
                "f14": f"样例股票{index:04d}",
            })
        pages = [
            {
                "rc": 0,
                "data": {"total": len(rows), "diff": rows[start:start + 100]},
            }
            for start in range(0, len(rows), 100)
        ]
        self.server.response_mode = "clist"
        self.server.custom_body = pages

        con = self.get_connection()
        result = con.execute(
            "SELECT count(*), count(DISTINCT symbol), min(symbol), max(symbol) "
            "FROM aki_stock_list(source='eastmoney');"
        ).fetchone()
        self.assertEqual(result[0], 2100)
        self.assertEqual(result[1], 2100)
        self.assertEqual(self.server.request_count, 21)

    def test_stock_list_total_mismatch_fails(self):
        """If source total changes between pages, batch fails with DUCKAKI_SOURCE_DATA."""
        fixture = json.loads((FIXTURES_DIR / "stock_list_pages.json").read_text(encoding="utf-8"))
        self.server.response_mode = "clist"
        self.server.custom_body = fixture["total_mismatch"]

        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute("SELECT * FROM aki_stock_list(source='eastmoney');").fetchall()
        self.assertIn("DUCKAKI_SOURCE_DATA", str(ctx.exception))

    def test_stock_list_duplicate_symbol_fails(self):
        """Duplicate symbols across pages raise DUCKAKI_SOURCE_DATA."""
        fixture = json.loads((FIXTURES_DIR / "stock_list_pages.json").read_text(encoding="utf-8"))
        self.server.response_mode = "clist"
        self.server.custom_body = fixture["duplicate_keys"]

        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute("SELECT * FROM aki_stock_list(source='eastmoney');").fetchall()
        self.assertIn("DUCKAKI_SOURCE_DATA", str(ctx.exception))

    def test_stock_list_external_access_disabled(self):
        """External access disabled blocks DESCRIBE and SELECT for stock_daily and stock_list during bind with 0 requests."""
        con = self.get_connection()
        con.execute("SET enable_external_access=false;")
        for sql in (
            "DESCRIBE SELECT * FROM aki_stock_daily('sz000001', DATE '2024-01-01', DATE '2024-01-05', source='eastmoney');",
            "DESCRIBE SELECT * FROM aki_stock_list(source='eastmoney');",
            "SELECT * FROM aki_stock_list(source='eastmoney');",
        ):
            with self.subTest(sql=sql):
                with self.assertRaises(Exception) as ctx:
                    con.execute(sql).fetchall()
                self.assertIn("DUCKAKI_EXTERNAL_ACCESS_DISABLED", str(ctx.exception))
        self.assertEqual(self.server.request_count, 0)

    def test_stock_list_zero_total_fails(self):
        """A clist response with total=0 fails with DUCKAKI_SOURCE_DATA."""
        self.server.response_mode = "clist"
        self.server.custom_body = [{"rc": 0, "data": {"total": 0, "diff": []}}]

        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute("SELECT * FROM aki_stock_list(source='eastmoney');").fetchall()
        self.assertIn("DUCKAKI_SOURCE_DATA", str(ctx.exception))
        self.assertEqual(self.server.request_count, 1)

    def test_stock_list_record_and_page_limit_exceeded(self):
        """A clist total exceeding MAX_LIST_RECORDS (10000) / MAX_LIST_PAGES (100) fails immediately."""
        self.server.response_mode = "clist"
        self.server.custom_body = [{"rc": 0, "data": {"total": 10001, "diff": []}}]

        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute("SELECT * FROM aki_stock_list(source='eastmoney');").fetchall()
        self.assertIn("DUCKAKI_LIMIT_EXCEEDED", str(ctx.exception))
        self.assertEqual(self.server.request_count, 1)

    def test_stock_list_page_body_limit_exceeded(self):
        """A single clist page exceeding 64 KiB fails with DUCKAKI_LIMIT_EXCEEDED."""
        self.server.response_mode = "clist"
        self.server.custom_body = [
            {"__status__": 200, "__raw__": "x" * (64 * 1024 + 128)}
        ]

        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute("SELECT * FROM aki_stock_list(source='eastmoney');").fetchall()
        self.assertIn("DUCKAKI_LIMIT_EXCEEDED", str(ctx.exception))
        self.assertEqual(self.server.request_count, 1)

    def test_stock_list_mid_pagination_http_429_fails_whole_batch(self):
        """An HTTP 429 on page 2 aborts the entire stock list without returning partial rows."""
        fixture = json.loads((FIXTURES_DIR / "stock_list_pages.json").read_text(encoding="utf-8"))
        self.server.response_mode = "clist"
        self.server.custom_body = [
            fixture["multi_page_success"][0],
            {"__status__": 429, "__raw__": "Too Many Requests"},
        ]

        con = self.get_connection()
        with self.assertRaises(Exception) as ctx:
            con.execute("SELECT * FROM aki_stock_list(source='eastmoney');").fetchall()
        self.assertIn("DUCKAKI_SOURCE_ACCESS", str(ctx.exception))
        self.assertEqual(self.server.request_count, 2)

    def test_stock_list_timeout_between_pages(self):
        """Stock list batch deadline fires between pages and returns DUCKAKI_SOURCE_ACCESS."""
        fixture = json.loads((FIXTURES_DIR / "stock_list_pages.json").read_text(encoding="utf-8"))
        self.server.response_mode = "clist"
        self.server.custom_body = [
            {
                "__status__": 200,
                "__delay_s__": 0.25,
                "__body__": fixture["multi_page_success"][0],
            },
            fixture["multi_page_success"][1],
        ]

        previous_timeout = os.environ.get("DUCKAKI_TEST_TIMEOUT_MS")
        os.environ["DUCKAKI_TEST_TIMEOUT_MS"] = "200"
        try:
            con = self.get_connection()
            with self.assertRaises(Exception) as ctx:
                con.execute("SELECT * FROM aki_stock_list(source='eastmoney');").fetchall()
            self.assertIn("DUCKAKI_SOURCE_ACCESS", str(ctx.exception))
        finally:
            if previous_timeout is None:
                os.environ.pop("DUCKAKI_TEST_TIMEOUT_MS", None)
            else:
                os.environ["DUCKAKI_TEST_TIMEOUT_MS"] = previous_timeout


class TestTencentDaily(TestDuckAkiBase):
    """Tencent daily source loopback contract coverage."""

    @classmethod
    def setUpClass(cls):
        super().setUpClass()
        cls.tencent_endpoint = f"http://127.0.0.1:{cls.server_port}/tencent"
        cls.tencent_fixtures = json.loads(
            TENCENT_FIXTURE_PATH.read_text(encoding="utf-8")
        )

    def setUp(self):
        super().setUp()
        self.previous_tencent_endpoint = os.environ.get(
            "DUCKAKI_TEST_TENCENT_ENDPOINT"
        )
        os.environ["DUCKAKI_TEST_TENCENT_ENDPOINT"] = self.tencent_endpoint

    def tearDown(self):
        if self.previous_tencent_endpoint is None:
            os.environ.pop("DUCKAKI_TEST_TENCENT_ENDPOINT", None)
        else:
            os.environ["DUCKAKI_TEST_TENCENT_ENDPOINT"] = (
                self.previous_tencent_endpoint
            )

    def use_fixture(self, key):
        self.server.response_mode = "custom"
        self.server.custom_body = json.dumps(self.tencent_fixtures[key])

    def assert_tencent_request(self, symbol, start, end, adjust, request_number):
        import urllib.parse

        parsed = urllib.parse.urlparse(self.server.last_path)
        self.assertEqual(parsed.path, "/tencent")
        self.assertEqual(
            urllib.parse.parse_qs(parsed.query, keep_blank_values=True),
            {
                "param": [
                    f"{symbol},day,{start},{end},640,{'' if adjust == 'none' else adjust}"
                ]
            },
        )
        self.assertEqual(self.server.request_count, request_number)

    def test_adjusted_daily_rows_match_12_column_contract_and_request(self):
        cases = (
            (
                "none_day",
                "none",
                (10.00, 10.20, 9.90, 10.10),
                101_000_000.0,
            ),
            (
                "qfq_qfqday",
                "qfq",
                (8.00, 8.20, 7.90, 8.10),
                81_000_000.0,
            ),
            (
                "hfq_hfqday",
                "hfq",
                (120.00, 122.00, 119.00, 121.00),
                1_210_000_000.0,
            ),
        )
        con = self.get_connection()

        for request_number, (fixture_key, adjust, prices, amount) in enumerate(
            cases, start=1
        ):
            with self.subTest(adjust=adjust):
                self.use_fixture(fixture_key)
                row = con.execute(
                    "SELECT symbol, trade_date, open, high, low, close, "
                    "volume_shares, amount, currency, source, adjustment, fetched_at "
                    "FROM aki_stock_daily("
                    "'sh600000', DATE '2024-01-02', DATE '2024-01-02', "
                    f"source='tencent', adjust='{adjust}')"
                ).fetchone()

                self.assertIsNotNone(row)
                self.assertEqual(row[0], "sh600000")
                self.assertEqual(row[1], date(2024, 1, 2))
                for index, expected in enumerate(prices, start=2):
                    self.assertAlmostEqual(row[index], expected)
                self.assertEqual(row[6], 10_000)
                self.assertAlmostEqual(row[7], amount)
                self.assertEqual(row[8], "CNY")
                self.assertEqual(row[9], "tencent")
                self.assertEqual(row[10], adjust)
                self.assertIsNotNone(row[11])
                self.assert_tencent_request(
                    "sh600000",
                    "2024-01-02",
                    "2024-01-02",
                    adjust,
                    request_number,
                )

    def test_tencent_share_volume_and_amount_units(self):
        cases = (
            ("sh688_volume_shares", "sh688012", 12_345, 6_230_000_000.0),
            ("sh689_volume_cdrs", "sh689009", 2_345, 707_900_000.0),
            ("other_code_volume_lots", "sz000001", 1_234_500, 1_245_225_000.0),
        )
        con = self.get_connection()

        for request_number, (fixture_key, symbol, volume, amount) in enumerate(
            cases, start=1
        ):
            with self.subTest(symbol=symbol):
                self.use_fixture(fixture_key)
                row = con.execute(
                    "SELECT symbol, trade_date, volume_shares, amount "
                    f"FROM aki_stock_daily('{symbol}', DATE '2024-02-01', "
                    "DATE '2024-02-01', source='tencent', adjust='none')"
                ).fetchone()

                self.assertIsNotNone(row)
                self.assertEqual(row[0], symbol)
                self.assertEqual(row[1], date(2024, 2, 1))
                self.assertEqual(row[2], volume)
                self.assertAlmostEqual(row[3], amount)
                self.assert_tencent_request(
                    symbol, "2024-02-01", "2024-02-01", "none", request_number
                )

    def test_matching_identity_confirms_empty_prelisting_window(self):
        self.use_fixture("prelisting_empty_matching_qt_identity")
        con = self.get_connection()
        rows = con.execute(
            "SELECT * FROM aki_stock_daily("
            "'sh689009', DATE '2019-01-01', DATE '2019-01-31', "
            "source='tencent', adjust='none')"
        ).fetchall()

        self.assertEqual(rows, [])
        self.assert_tencent_request(
            "sh689009", "2019-01-01", "2019-01-31", "none", 1
        )

    def test_invalid_identity_duplicate_end_bound_and_qfq_fallback_fail_atomically(self):
        cases = (
            (
                "identity_mismatch_in_qt",
                "sh600000",
                "2024-04-01",
                "2024-04-01",
                "none",
            ),
            (
                "duplicate_dates",
                "sh600000",
                "2024-03-01",
                "2024-03-01",
                "none",
            ),
            (
                "end_date_overflow_request_2024_01_02",
                "sh600000",
                "2024-01-02",
                "2024-01-02",
                "none",
            ),
            (
                "ordinary_day_fallback_for_qfq_request",
                "sh688981",
                "2026-02-12",
                "2026-02-12",
                "qfq",
            ),
        )
        con = self.get_connection()

        for request_number, (fixture_key, symbol, start, end, adjust) in enumerate(
            cases, start=1
        ):
            with self.subTest(fixture=fixture_key):
                self.use_fixture(fixture_key)
                with self.assertRaises(Exception) as ctx:
                    con.execute(
                        "SELECT * FROM aki_stock_daily("
                        f"'{symbol}', DATE '{start}', DATE '{end}', "
                        f"source='tencent', adjust='{adjust}')"
                    ).fetchall()

                self.assertIn("DUCKAKI_SOURCE_DATA", str(ctx.exception))
                self.assert_tencent_request(
                    symbol, start, end, adjust, request_number
                )

    def test_describe_and_ordinary_explain_do_not_request_tencent_data(self):
        con = self.get_connection()
        query = (
            "SELECT * FROM aki_stock_daily("
            "'sh600000', DATE '2024-01-02', DATE '2024-01-02', "
            "source='tencent', adjust='qfq')"
        )

        con.execute(f"DESCRIBE {query}").fetchall()
        con.execute(f"EXPLAIN {query}").fetchall()

        self.assertEqual(self.server.request_count, 0)

    def test_slow_tencent_response_respects_short_deadline(self):
        self.use_fixture("none_day")
        self.server.response_mode = "slow_drip"
        previous_timeout = os.environ.get("DUCKAKI_TEST_TIMEOUT_MS")
        os.environ["DUCKAKI_TEST_TIMEOUT_MS"] = "120"
        started = time.perf_counter()
        try:
            con = self.get_connection()
            with self.assertRaises(Exception) as ctx:
                con.execute(
                    "SELECT * FROM aki_stock_daily("
                    "'sh600000', DATE '2024-01-02', DATE '2024-01-02', "
                    "source='tencent', adjust='none')"
                ).fetchall()
            elapsed = time.perf_counter() - started

            self.assertIn("DUCKAKI_SOURCE_ACCESS", str(ctx.exception))
            self.assertLess(elapsed, 1.0)
            self.assertEqual(self.server.request_count, 1)
            self.assert_tencent_request(
                "sh600000", "2024-01-02", "2024-01-02", "none", 1
            )
        finally:
            if previous_timeout is None:
                os.environ.pop("DUCKAKI_TEST_TIMEOUT_MS", None)
            else:
                os.environ["DUCKAKI_TEST_TIMEOUT_MS"] = previous_timeout

    def test_interrupt_during_slow_tencent_body_returns_no_partial_rows(self):
        fixture = json.loads(
            json.dumps(
                self.tencent_fixtures[
                    "full_640_sufficient_lookback_start_2024_06_01_end_2025_10_01"
                ]
            )
        )
        fixture["data"]["sh600000"]["day"] = fixture["data"]["sh600000"]["day"][:366]
        self.server.response_mode = "slow_body"
        self.server.custom_body = json.dumps(fixture)
        con = self.get_connection()
        returned_rows = []
        errors = []
        query = (
            "SELECT * FROM aki_stock_daily("
            "'sh600000', DATE '2024-01-01', DATE '2024-12-31', "
            "source='tencent', adjust='none')"
        )

        def consume_query():
            try:
                cursor = con.execute(query)
                while True:
                    batch = cursor.fetchmany(64)
                    if not batch:
                        break
                    returned_rows.extend(batch)
            except Exception as error:
                errors.append(error)

        thread = threading.Thread(target=consume_query)
        thread.start()
        self.assertTrue(self.server.request_started.wait(2.0))
        self.assertTrue(self.server.body_started.wait(2.0))
        con.interrupt()
        thread.join(timeout=4.0)

        self.assertFalse(thread.is_alive(), "Tencent query should terminate after interrupt")
        self.assertTrue(errors, "Tencent query should fail after interrupt")
        self.assertTrue(
            any("Interrupt" in str(error) or "INTERRUPT" in str(error) for error in errors),
            errors,
        )
        self.assertEqual(returned_rows, [])
        self.assertEqual(self.server.request_count, 1)

if __name__ == "__main__":
    unittest.main()
