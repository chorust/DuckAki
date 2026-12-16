# G2 Source Validation Status

**Status: partial; not a complete live-source acceptance.** This report separates the point-in-time source observations recorded in `specs/002-adjust-datasets-release/research.md` from the synthetic fixtures used by offline regressions.

## Verification environment

- Research observations in the Spec 002 note were collected on 2026-10-23. The note says the raw responses were not retained in the repository.
- During this implementation pass, a direct Eastmoney ETF K-line request for `secid=1.510300`, `2024-10-08`, `fqt=0` returned `curl: (52) Empty reply from server` on 2026-12-15. No current live ETF or index response was obtained.
- Stock daily adjustment and stock-list fixtures are offline test inputs, not live-source evidence.

## Stock daily adjustments

The 2026-10-23 research note records these source observations for `sz000001` on the 2024-06-14 ex-dividend date:

- Eastmoney `fqt=0`, `fqt=1`, and `fqt=2` returned the same response envelope fields.
- OHLC and derived price fields differed by adjustment; volume, amount, and turnover-rate fields were byte-identical across the three responses according to the recorded SHA-1 comparison.
- The raw response bodies and the compared SHA-1 values were not preserved, so this repository cannot independently reproduce those exact live values.
- The note also records negative historical `qfq` prices and Eastmoney's `fqt=0/1/2` mapping. These observations are point-in-time research, not a live check from this implementation pass.

The offline regression checks the parser mapping, `adjustment` output, negative finite prices, and volume/amount invariance using synthetic response fixtures. It does not establish current Eastmoney availability or validate the fixture rows as market data.

## Stock list pagination

The 2026-10-23 research note records a live Eastmoney clist sample with `total=5925`, 60 pages at 100 rows per page, 5,925 unique codes, and a final page of 25 rows. It also records observed non-stock rows, deprecated codes, delisted names, and names containing full-width characters or embedded spaces. Raw page bodies were not retained.

The offline regression uses synthetic pages to check pagination, total consistency, filtering, name preservation, and output across the 2,048-row DuckDB vector boundary. The live page count and source examples remain historical observations from the research note.

## Withdrawn ETF/index scope

At the user's direction, ETF and index daily data were removed from the product scope because Eastmoney historical `f56/f57` raw field evidence could not be obtained. No ETF/index field mapping, volume conversion, or code-range coverage was verified, and this scope did not pass G2. The official SSE protocol, observed SSE reference rows, and Eastmoney research history remain linked in [`specs/002-adjust-datasets-release/research.md`](../../specs/002-adjust-datasets-release/research.md) as research evidence only. Current product support is dataset discovery, stock daily, and stock list.

## Current regression coverage

`make test_offline` exercises the four DuckDB versions with offline fixtures on macOS arm64. It checks parser and SQL contracts without contacting Eastmoney. A successful offline run is not a G2 live-source pass.
