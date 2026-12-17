//! Native V2 C API bindings for DuckDB 2.0.0+.
//!
//! This module is compiled only when the `v2` feature is enabled. It registers the
//! same table functions as the V1 bindings (`src/bindings.rs`) through
//! `duckdb_neo::table_function::TableFunctionBuilder`, and shares `core` and
//! `eastmoney` for request validation, fetching and result checks.

use crate::core::{
    Adjustment, BlockTradeRequest, DailyRequest, DuckAkiError, ListRequest,
    ALLOWED_ADJUSTMENTS_MSG, DELIVERED_CAPABILITIES,
};
use crate::eastmoney;
use duckdb_loadable_macros::duckdb_entrypoint_c_api_v2;
use duckdb_neo::bind_arguments::BindArgument;
use duckdb_neo::connection::Context;
use duckdb_neo::extension::Extension;
use duckdb_neo::data_chunk::DataChunkRef;
use duckdb_neo::logical_type::LogicalType;
use duckdb_neo::signature::{FunctionParameter, FunctionParameterKind, SignatureBuilder};
use duckdb_neo::table_function::{
    BindFunctionHandle, ExecColumnInfo, InitColumnData, TableFunctionBuilder, TableFunctionCallbacks,
};
use duckdb_neo::types::{DateValue, TimestampTzValue};
use duckdb_neo::Result as NeoResult;
use std::error::Error;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

struct PanicIsolated<T>(T);

fn isolate_callback<T>(callback: impl FnOnce() -> NeoResult<T>) -> NeoResult<T> {
    match catch_unwind(AssertUnwindSafe(|| {
        #[cfg(feature = "test-support")]
        if std::env::var("DUCKAKI_TEST_PANIC").as_deref() == Ok("bind") {
            std::panic::resume_unwind(Box::new("sensitive test panic payload"));
        }
        callback()
    })) {
        Ok(result) => result,
        Err(_) => Err(duckdb_neo::Error::api_error(
            "DUCKAKI_INTERNAL: internal error occurred",
        )),
    }
}

impl<T: TableFunctionCallbacks> TableFunctionCallbacks for PanicIsolated<T> {
    type BindData = T::BindData;
    type GlobalState = T::GlobalState;
    type LocalState = T::LocalState;

    fn bind(
        &self,
        context: &Context,
        arguments: Vec<BindArgument>,
        bind_handle: BindFunctionHandle<'_>,
    ) -> NeoResult<Self::BindData> {
        isolate_callback(|| self.0.bind(context, arguments, bind_handle))
    }

    fn init_global_state(
        &self,
        bind_data: &Self::BindData,
        context: &Context,
        column_data: InitColumnData<'_>,
    ) -> NeoResult<(Option<Self::GlobalState>, Option<usize>)> {
        isolate_callback(|| self.0.init_global_state(bind_data, context, column_data))
    }

    fn init_local_state(
        &self,
        bind_data: &Self::BindData,
        global_state: Option<&Self::GlobalState>,
        context: &Context,
        column_data: InitColumnData<'_>,
    ) -> NeoResult<Option<Self::LocalState>> {
        isolate_callback(|| self.0.init_local_state(bind_data, global_state, context, column_data))
    }

    fn exec(
        &self,
        bind_data: &Self::BindData,
        global_state: Option<&Self::GlobalState>,
        local_state: Option<&mut Self::LocalState>,
        context: &Context,
        output: DataChunkRef<'_>,
        column_info: ExecColumnInfo<'_>,
    ) -> NeoResult<()> {
        isolate_callback(|| {
            self.0.exec(
                bind_data,
                global_state,
                local_state,
                context,
                output,
                column_info,
            )
        })
    }

    fn progress(
        &self,
        bind_data: &Self::BindData,
        global_state: Option<&Self::GlobalState>,
        context: &Context,
    ) -> NeoResult<Option<f64>> {
        isolate_callback(|| self.0.progress(bind_data, global_state, context))
    }
}

// -------------------------------------------------------------
// Error conversion
// -------------------------------------------------------------

fn to_neo_error(error: DuckAkiError) -> duckdb_neo::Error {
    duckdb_neo::Error::api_error(error.to_string())
}

fn external_access_enabled(context: &Context) -> duckdb_neo::Result<bool> {
    let config = context.config()?;
    match config.try_get_value("enable_external_access")? {
        Some((value, _scope)) => match value.get::<bool>()? {
            Some(enabled) => Ok(enabled),
            None => Ok(false),
        },
        None => Ok(false),
    }
}

fn bind_argument_string(argument: &BindArgument, name: &str) -> NeoResult<String> {
    let handle = argument.value.as_ref().ok_or_else(|| {
        to_neo_error(DuckAkiError::InvalidArgument(format!("{name} parameter must be a constant value")))
    })?;
    if handle.is_null()? {
        return Err(to_neo_error(DuckAkiError::InvalidArgument(
            format!("{name} parameter cannot be NULL"),
        )));
    }
    Ok(handle.dbg_string()?)
}

fn bind_argument_date(argument: &BindArgument, name: &str) -> NeoResult<DateValue> {
    let handle = argument.value.as_ref().ok_or_else(|| {
        to_neo_error(DuckAkiError::InvalidArgument(format!("{name} parameter must be a constant value")))
    })?;
    if handle.is_null()? {
        return Err(to_neo_error(DuckAkiError::InvalidArgument(
            format!("{name} parameter cannot be NULL"),
        )));
    }
    handle
        .get::<DateValue>()?
        .ok_or_else(|| to_neo_error(DuckAkiError::InvalidArgument(format!("{name} parameter cannot be NULL"))))
}

fn date_value_to_naive(value: DateValue) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::from_ymd_opt(1970, 1, 1)?.checked_add_signed(chrono::Duration::days(value.0 as i64))
}

fn naive_to_date_value(value: chrono::NaiveDate) -> DateValue {
    let epoch = chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();
    DateValue((value - epoch).num_days() as i32)
}

// -------------------------------------------------------------
// Shared bind helpers for daily entries
// -------------------------------------------------------------

fn bind_argument_adjust(argument: &BindArgument) -> NeoResult<Adjustment> {
    let handle = argument.value.as_ref().ok_or_else(|| {
        to_neo_error(DuckAkiError::InvalidArgument(format!(
            "adjust parameter must be a constant value, {ALLOWED_ADJUSTMENTS_MSG}"
        )))
    })?;
    if handle.is_null()? {
        return Err(to_neo_error(DuckAkiError::InvalidArgument(format!(
            "adjust parameter cannot be NULL, {ALLOWED_ADJUSTMENTS_MSG}"
        ))));
    }
    Adjustment::parse(&handle.dbg_string()?).map_err(to_neo_error)
}

fn bind_daily(
    context: &Context,
    arguments: &[BindArgument],
    bind_handle: &BindFunctionHandle<'_>,
) -> NeoResult<DailyBindData> {
    if !external_access_enabled(context)? {
        return Err(to_neo_error(DuckAkiError::ExternalAccessDisabled(
            "external access is disabled in DuckDB configuration".to_string(),
        )));
    }

    let symbol = bind_argument_string(&arguments[0], "symbol")?;
    let start_date = bind_argument_date(&arguments[1], "start_date")?;
    let end_date = bind_argument_date(&arguments[2], "end_date")?;
    let source = bind_argument_string(&arguments[3], "source")?;
    let adjust = bind_argument_adjust(&arguments[4])?;

    let (start, end) = match (date_value_to_naive(start_date), date_value_to_naive(end_date)) {
        (Some(start), Some(end)) => (start, end),
        _ => {
            return Err(to_neo_error(DuckAkiError::InvalidArgument(
                "date parameter is out of range".to_string(),
            )));
        }
    };

    let request = DailyRequest::with_adjust(symbol, start, end, source, adjust)
        .map_err(to_neo_error)?;

    for (name, kind_arg) in STOCK_COLUMNS {
        bind_handle.add_result_column(name, &logical_type_for(context, *kind_arg)?)?;
    }

    let days = (request.end_date - request.start_date).num_days() + 1;
    bind_handle.set_cardinality(days as usize, false)?;
    bind_handle.set_order(duckdb_neo::table_function::OrderPreservation::None)?;

    Ok(DailyBindData { request })
}

#[derive(Clone, Copy)]
enum LogicalTypeIdArg {
    Varchar,
    Date,
    Double,
    Bigint,
    TimestampTz,
}

fn logical_type_for(context: &Context, kind: LogicalTypeIdArg) -> NeoResult<LogicalType> {
    use duckdb_neo::logical_type::LogicalTypeID;
    match kind {
        LogicalTypeIdArg::Varchar => {
            LogicalType::create_from_id(context, LogicalTypeID::DUCKDB_V2_LOGICAL_TYPE_ID_VARCHAR, duckdb_neo::Parameters::None)
        }
        LogicalTypeIdArg::Date => {
            LogicalType::create_from_id(context, LogicalTypeID::DUCKDB_V2_LOGICAL_TYPE_ID_DATE, duckdb_neo::Parameters::None)
        }
        LogicalTypeIdArg::Double => {
            LogicalType::create_from_id(context, LogicalTypeID::DUCKDB_V2_LOGICAL_TYPE_ID_DOUBLE, duckdb_neo::Parameters::None)
        }
        LogicalTypeIdArg::Bigint => {
            LogicalType::create_from_id(context, LogicalTypeID::DUCKDB_V2_LOGICAL_TYPE_ID_BIGINT, duckdb_neo::Parameters::None)
        }
        LogicalTypeIdArg::TimestampTz => {
            LogicalType::create_from_id(context, LogicalTypeID::DUCKDB_V2_LOGICAL_TYPE_ID_TIMESTAMP_TZ, duckdb_neo::Parameters::None)
        }
    }
}

const STOCK_COLUMNS: &[(&str, LogicalTypeIdArg)] = &[
    ("symbol", LogicalTypeIdArg::Varchar),
    ("trade_date", LogicalTypeIdArg::Date),
    ("open", LogicalTypeIdArg::Double),
    ("high", LogicalTypeIdArg::Double),
    ("low", LogicalTypeIdArg::Double),
    ("close", LogicalTypeIdArg::Double),
    ("volume_shares", LogicalTypeIdArg::Bigint),
    ("amount", LogicalTypeIdArg::Double),
    ("currency", LogicalTypeIdArg::Varchar),
    ("source", LogicalTypeIdArg::Varchar),
    ("adjustment", LogicalTypeIdArg::Varchar),
    ("fetched_at", LogicalTypeIdArg::TimestampTz),
];

#[cfg(feature = "delivered-eastmoney-block-trades")]
const BLOCK_TRADE_COLUMNS: &[(&str, LogicalTypeIdArg)] = &[
    ("symbol", LogicalTypeIdArg::Varchar),
    ("trade_date", LogicalTypeIdArg::Date),
    ("deal_price", LogicalTypeIdArg::Double),
    ("volume_shares", LogicalTypeIdArg::Bigint),
    ("amount", LogicalTypeIdArg::Double),
    ("premium_ratio", LogicalTypeIdArg::Double),
    ("buyer_branch", LogicalTypeIdArg::Varchar),
    ("seller_branch", LogicalTypeIdArg::Varchar),
    ("currency", LogicalTypeIdArg::Varchar),
    ("source", LogicalTypeIdArg::Varchar),
    ("fetched_at", LogicalTypeIdArg::TimestampTz),
];

// -------------------------------------------------------------
// aki_stock_daily
// -------------------------------------------------------------

struct DailyBindData {
    request: DailyRequest,
}

struct DailyFunc;

impl DailyFunc {
    fn signature() -> SignatureBuilder {
        SignatureBuilder::new()
            .param(FunctionParameter::new::<String>("symbol"))
            .param(FunctionParameter::new::<DateValue>("start_date"))
            .param(FunctionParameter::new::<DateValue>("end_date"))
            .param(
                FunctionParameter::with_default("source", "".to_string()).kind(FunctionParameterKind::Named),
            )
            .param(
                FunctionParameter::with_default("adjust", "none".to_string()).kind(FunctionParameterKind::Named),
            )
    }
}

struct DailyGlobalState {
    records: Vec<crate::core::DailyRecord>,
    index: Mutex<usize>,
}

impl TableFunctionCallbacks for DailyFunc {
    type BindData = DailyBindData;
    type GlobalState = DailyGlobalState;
    type LocalState = ();

    fn bind(
        &self,
        context: &Context,
        arguments: Vec<BindArgument>,
        bind_handle: BindFunctionHandle<'_>,
    ) -> NeoResult<Self::BindData> {
        if arguments.len() < 5 {
            return Err(to_neo_error(DuckAkiError::InvalidArgument(
                "source and adjust parameters are required".to_string(),
            )));
        }

        bind_daily(context, &arguments, &bind_handle)
    }

    fn init_global_state(
        &self,
        bind_data: &Self::BindData,
        context: &Context,
        _column_data: InitColumnData<'_>,
    ) -> NeoResult<(Option<Self::GlobalState>, Option<usize>)> {
        if !external_access_enabled(context)? {
            return Err(to_neo_error(DuckAkiError::ExternalAccessDisabled(
                "external access was disabled prior to execution".to_string(),
            )));
        }
        let batch = crate::core::fetch_and_validate_daily(&bind_data.request).map_err(to_neo_error)?;
        Ok((
            Some(DailyGlobalState {
                records: batch.records,
                index: Mutex::new(0),
            }),
            Some(1),
        ))
    }

    fn init_local_state(
        &self,
        _bind_data: &Self::BindData,
        _global_state: Option<&Self::GlobalState>,
        _context: &Context,
        _column_data: InitColumnData<'_>,
    ) -> NeoResult<Option<Self::LocalState>> {
        Ok(Some(()))
    }

    fn exec(
        &self,
        _bind_data: &Self::BindData,
        global_state: Option<&Self::GlobalState>,
        _local_state: Option<&mut Self::LocalState>,
        _context: &Context,
        mut output: DataChunkRef<'_>,
        _column_info: ExecColumnInfo<'_>,
    ) -> NeoResult<()> {
        let state = global_state
            .ok_or_else(|| duckdb_neo::Error::api_error("missing global state".to_string()))?;
        let mut guard = state
            .index
            .lock()
            .map_err(|_| duckdb_neo::Error::api_error("state lock poisoned".to_string()))?;

        let total = state.records.len();
        if *guard >= total {
            output.get_vector_at_mut::<String>(0)?.set_size(0)?;
            return Ok(());
        }

        let capacity = output.capacity()?;
        let to_emit = (total - *guard).min(capacity);

        let start = *guard;
        let end = start + to_emit;

        {
            let mut vector = output.get_vector_at_mut::<String>(0)?;
            vector.set_size(to_emit)?;
            let mut writer = vector.writer()?;
            for row in 0..to_emit {
                writer.set(row, Some(state.records[start + row].symbol.as_str()))?;
            }
        }
        {
            let mut vector = output.get_vector_at_mut::<DateValue>(1)?;
            vector.set_size(to_emit)?;
            let mut writer = vector.writer()?;
            for row in 0..to_emit {
                writer.set(row, Some(naive_to_date_value(state.records[start + row].trade_date)))?;
            }
        }
        for (column, pick) in [
            (2usize, 0usize),
            (3, 1),
            (4, 2),
            (5, 3),
        ] {
            let mut vector = output.get_vector_at_mut::<f64>(column)?;
            vector.set_size(to_emit)?;
            let mut writer = vector.writer()?;
            for row in 0..to_emit {
                let record = &state.records[start + row];
                let value = match pick {
                    0 => record.open,
                    1 => record.high,
                    2 => record.low,
                    _ => record.close,
                };
                writer.set(row, Some(value))?;
            }
        }
        // volume column: index 6, i64
        {
            let mut vector = output.get_vector_at_mut::<i64>(6)?;
            vector.set_size(to_emit)?;
            let mut writer = vector.writer()?;
            for row in 0..to_emit {
                let record = &state.records[start + row];
                writer.set(row, record.volume_shares)?;
            }
        }
        {
            let mut vector = output.get_vector_at_mut::<f64>(7)?;
            vector.set_size(to_emit)?;
            let mut writer = vector.writer()?;
            for row in 0..to_emit {
                writer.set(row, state.records[start + row].amount)?;
            }
        }
        {
            let mut vector = output.get_vector_at_mut::<String>(8)?;
            vector.set_size(to_emit)?;
            let mut writer = vector.writer()?;
            for row in 0..to_emit {
                writer.set(row, Some(state.records[start + row].currency.as_str()))?;
            }
        }
        {
            let mut vector = output.get_vector_at_mut::<String>(9)?;
            vector.set_size(to_emit)?;
            let mut writer = vector.writer()?;
            for row in 0..to_emit {
                writer.set(row, Some(state.records[start + row].source.as_str()))?;
            }
        }

        let mut vector = output.get_vector_at_mut::<String>(10)?;
        vector.set_size(to_emit)?;
        let mut writer = vector.writer()?;
        for row in 0..to_emit {
            writer.set(row, Some(state.records[start + row].adjustment.as_str()))?;
        }
        let mut vector = output.get_vector_at_mut::<TimestampTzValue>(11)?;
        vector.set_size(to_emit)?;
        let mut writer = vector.writer()?;
        for row in 0..to_emit {
            writer.set(
                row,
                Some(TimestampTzValue(state.records[start + row].fetched_at_micros)),
            )?;
        }

        *guard = end;
        Ok(())
    }
}

#[cfg(feature = "delivered-eastmoney-block-trades")]
fn write_column<T, R>(
    output: &mut DataChunkRef<'_>,
    column: usize,
    records: &[R],
    mut extract: impl for<'r> FnMut(&'r R) -> Option<T::Write<'r>>,
) -> NeoResult<()>
where
    T: duckdb_neo::vector::WritableVectorElement,
{
    let mut vector = output.get_vector_at_mut::<T>(column)?;
    vector.set_size(records.len())?;
    let mut writer = vector.writer()?;
    for (row, record) in records.iter().enumerate() {
        writer.set(row, extract(record))?;
    }
    Ok(())
}

#[cfg(feature = "delivered-eastmoney-block-trades")]
struct BlockTradesBindData {
    request: BlockTradeRequest,
}

#[cfg(feature = "delivered-eastmoney-block-trades")]
struct BlockTradesFunc;

#[cfg(feature = "delivered-eastmoney-block-trades")]
struct BlockTradesGlobalState {
    records: Vec<crate::core::BlockTradeRecord>,
    index: Mutex<usize>,
}

#[cfg(feature = "delivered-eastmoney-block-trades")]
impl BlockTradesFunc {
    fn signature() -> SignatureBuilder {
        SignatureBuilder::new()
            .param(FunctionParameter::new::<String>("symbol"))
            .param(FunctionParameter::new::<DateValue>("start_date"))
            .param(FunctionParameter::new::<DateValue>("end_date"))
            .param(
                FunctionParameter::with_default("source", "".to_string())
                    .kind(FunctionParameterKind::Named),
            )
    }
}

#[cfg(feature = "delivered-eastmoney-block-trades")]
impl TableFunctionCallbacks for BlockTradesFunc {
    type BindData = BlockTradesBindData;
    type GlobalState = BlockTradesGlobalState;
    type LocalState = ();

    fn bind(
        &self,
        context: &Context,
        arguments: Vec<BindArgument>,
        bind_handle: BindFunctionHandle<'_>,
    ) -> NeoResult<Self::BindData> {
        if !external_access_enabled(context)? {
            return Err(to_neo_error(DuckAkiError::ExternalAccessDisabled(
                "external access is disabled in DuckDB configuration".to_string(),
            )));
        }
        if arguments.len() < 4 {
            return Err(to_neo_error(DuckAkiError::InvalidArgument(
                "source parameter is required".to_string(),
            )));
        }
        let symbol = bind_argument_string(&arguments[0], "symbol")?;
        let start_date = bind_argument_date(&arguments[1], "start_date")?;
        let end_date = bind_argument_date(&arguments[2], "end_date")?;
        let source = bind_argument_string(&arguments[3], "source")?;
        let (start, end) = match (date_value_to_naive(start_date), date_value_to_naive(end_date)) {
            (Some(start), Some(end)) => (start, end),
            _ => {
                return Err(to_neo_error(DuckAkiError::InvalidArgument(
                    "date parameter is out of range".to_string(),
                )));
            }
        };
        let request = BlockTradeRequest::new(symbol, start, end, source).map_err(to_neo_error)?;
        for (name, kind) in BLOCK_TRADE_COLUMNS {
            bind_handle.add_result_column(name, &logical_type_for(context, *kind)?)?;
        }
        bind_handle.set_cardinality(crate::core::MAX_BLOCK_TRADE_RECORDS, false)?;
        bind_handle.set_order(duckdb_neo::table_function::OrderPreservation::None)?;
        Ok(BlockTradesBindData { request })
    }

    fn init_global_state(
        &self,
        bind_data: &Self::BindData,
        context: &Context,
        _column_data: InitColumnData<'_>,
    ) -> NeoResult<(Option<Self::GlobalState>, Option<usize>)> {
        if !external_access_enabled(context)? {
            return Err(to_neo_error(DuckAkiError::ExternalAccessDisabled(
                "external access was disabled prior to execution".to_string(),
            )));
        }
        let batch = crate::core::fetch_and_validate_block_trades(&bind_data.request)
            .map_err(to_neo_error)?;
        Ok((
            Some(BlockTradesGlobalState {
                records: batch.records,
                index: Mutex::new(0),
            }),
            Some(1),
        ))
    }

    fn init_local_state(
        &self,
        _bind_data: &Self::BindData,
        _global_state: Option<&Self::GlobalState>,
        _context: &Context,
        _column_data: InitColumnData<'_>,
    ) -> NeoResult<Option<Self::LocalState>> {
        Ok(Some(()))
    }

    fn exec(
        &self,
        _bind_data: &Self::BindData,
        global_state: Option<&Self::GlobalState>,
        _local_state: Option<&mut Self::LocalState>,
        _context: &Context,
        mut output: DataChunkRef<'_>,
        _column_info: ExecColumnInfo<'_>,
    ) -> NeoResult<()> {
        let state = global_state
            .ok_or_else(|| duckdb_neo::Error::api_error("missing global state".to_string()))?;
        let mut index = state
            .index
            .lock()
            .map_err(|_| duckdb_neo::Error::api_error("state lock poisoned".to_string()))?;
        let start = *index;
        let total = state.records.len();
        if start >= total {
            output.get_vector_at_mut::<String>(0)?.set_size(0)?;
            return Ok(());
        }
        let count = (total - start).min(output.capacity()?);
        let end = start + count;

        let slice = &state.records[start..end];
        write_column::<String, _>(&mut output, 0, slice, |record| Some(record.symbol.as_str()))?;
        write_column::<DateValue, _>(&mut output, 1, slice, |record| {
            Some(naive_to_date_value(record.trade_date))
        })?;
        write_column::<f64, _>(&mut output, 2, slice, |record| Some(record.deal_price))?;
        write_column::<i64, _>(&mut output, 3, slice, |record| Some(record.volume_shares))?;
        write_column::<f64, _>(&mut output, 4, slice, |record| Some(record.amount))?;
        write_column::<f64, _>(&mut output, 5, slice, |record| record.premium_ratio)?;
        write_column::<String, _>(&mut output, 6, slice, |record| record.buyer_branch.as_deref())?;
        write_column::<String, _>(&mut output, 7, slice, |record| record.seller_branch.as_deref())?;
        write_column::<String, _>(&mut output, 8, slice, |record| Some(record.currency.as_str()))?;
        write_column::<String, _>(&mut output, 9, slice, |record| Some(record.source.as_str()))?;
        write_column::<TimestampTzValue, _>(&mut output, 10, slice, |record| {
            Some(TimestampTzValue(record.fetched_at_micros))
        })?;
        *index = end;
        Ok(())
    }
}

// -------------------------------------------------------------
// aki_stock_list
// -------------------------------------------------------------

struct StockListBindData {
    request: ListRequest,
}

struct StockListFunc;

struct StockListGlobalState {
    listings: Vec<crate::core::StockListing>,
    index: Mutex<usize>,
}

const LIST_COLUMNS: &[(&str, LogicalTypeIdArg)] = &[
    ("symbol", LogicalTypeIdArg::Varchar),
    ("name", LogicalTypeIdArg::Varchar),
    ("exchange", LogicalTypeIdArg::Varchar),
    ("source", LogicalTypeIdArg::Varchar),
    ("fetched_at", LogicalTypeIdArg::TimestampTz),
];

impl StockListFunc {
    fn signature() -> SignatureBuilder {
        SignatureBuilder::new().param(
            FunctionParameter::with_default("source", "".to_string()).kind(FunctionParameterKind::Named),
        )
    }
}

impl TableFunctionCallbacks for StockListFunc {
    type BindData = StockListBindData;
    type GlobalState = StockListGlobalState;
    type LocalState = ();

    fn bind(
        &self,
        context: &Context,
        arguments: Vec<BindArgument>,
        bind_handle: BindFunctionHandle<'_>,
    ) -> NeoResult<Self::BindData> {
        if !external_access_enabled(context)? {
            return Err(to_neo_error(DuckAkiError::ExternalAccessDisabled(
                "external access is disabled in DuckDB configuration".to_string(),
            )));
        }
        if arguments.is_empty() {
            return Err(to_neo_error(DuckAkiError::InvalidArgument(
                "source parameter is required".to_string(),
            )));
        }
        let source = bind_argument_string(&arguments[0], "source")?;
        let request = ListRequest::new(source).map_err(to_neo_error)?;

        for (name, kind) in LIST_COLUMNS {
            bind_handle.add_result_column(name, &logical_type_for(context, *kind)?)?;
        }
        bind_handle.set_cardinality(6000, false)?;
        bind_handle.set_order(duckdb_neo::table_function::OrderPreservation::None)?;

        Ok(StockListBindData { request })
    }

    fn init_global_state(
        &self,
        bind_data: &Self::BindData,
        context: &Context,
        _column_data: InitColumnData<'_>,
    ) -> NeoResult<(Option<Self::GlobalState>, Option<usize>)> {
        if !external_access_enabled(context)? {
            return Err(to_neo_error(DuckAkiError::ExternalAccessDisabled(
                "external access was disabled prior to execution".to_string(),
            )));
        }
        // DuckDB C API v2 (`duckdb_v2_context_handle`) does not expose a query-interrupted
        // predicate to loadable extensions; inter-page cancellation hook stays wired for it.
        let listings =
            eastmoney::fetch_and_validate_stock_list_with_cancel(&bind_data.request, || false)
                .map_err(to_neo_error)?;
        Ok((
            Some(StockListGlobalState {
                listings,
                index: Mutex::new(0),
            }),
            Some(1),
        ))
    }

    fn init_local_state(
        &self,
        _bind_data: &Self::BindData,
        _global_state: Option<&Self::GlobalState>,
        _context: &Context,
        _column_data: InitColumnData<'_>,
    ) -> NeoResult<Option<Self::LocalState>> {
        Ok(Some(()))
    }

    fn exec(
        &self,
        _bind_data: &Self::BindData,
        global_state: Option<&Self::GlobalState>,
        _local_state: Option<&mut Self::LocalState>,
        _context: &Context,
        mut output: DataChunkRef<'_>,
        _column_info: ExecColumnInfo<'_>,
    ) -> NeoResult<()> {
        let state = global_state
            .ok_or_else(|| duckdb_neo::Error::api_error("missing global state".to_string()))?;
        let mut guard = state
            .index
            .lock()
            .map_err(|_| duckdb_neo::Error::api_error("state lock poisoned".to_string()))?;

        let total = state.listings.len();
        if *guard >= total {
            output.get_vector_at_mut::<String>(0)?.set_size(0)?;
            return Ok(());
        }

        let capacity = output.capacity()?;
        let to_emit = (total - *guard).min(capacity);
        let start = *guard;

        for (column, pick) in [(0usize, 0usize), (1, 1), (2, 2), (3, 3)] {
            let mut vector = output.get_vector_at_mut::<String>(column)?;
            vector.set_size(to_emit)?;
            let mut writer = vector.writer()?;
            for row in 0..to_emit {
                let listing = &state.listings[start + row];
                let value = match pick {
                    0 => listing.symbol.clone(),
                    1 => listing.name.clone(),
                    2 => listing.exchange.clone(),
                    _ => listing.source.clone(),
                };
                writer.set(row, Some(value.as_str()))?;
            }
        }
        {
            let mut vector = output.get_vector_at_mut::<TimestampTzValue>(4)?;
            vector.set_size(to_emit)?;
            let mut writer = vector.writer()?;
            for row in 0..to_emit {
                writer.set(
                    row,
                    Some(TimestampTzValue(state.listings[start + row].fetched_at_micros)),
                )?;
            }
        }

        *guard = start + to_emit;
        Ok(())
    }
}

// -------------------------------------------------------------
// aki_datasets
// -------------------------------------------------------------

struct DatasetsFunc;

struct DatasetsGlobalState {
    index: Mutex<usize>,
}

const DATASET_COLUMNS: &[(&str, LogicalTypeIdArg)] = &[
    ("dataset", LogicalTypeIdArg::Varchar),
    ("function_name", LogicalTypeIdArg::Varchar),
    ("source", LogicalTypeIdArg::Varchar),
    ("description", LogicalTypeIdArg::Varchar),
];

impl TableFunctionCallbacks for DatasetsFunc {
    type BindData = ();
    type GlobalState = DatasetsGlobalState;
    type LocalState = ();

    fn bind(
        &self,
        context: &Context,
        _arguments: Vec<BindArgument>,
        bind_handle: BindFunctionHandle<'_>,
    ) -> NeoResult<Self::BindData> {
        for (name, kind) in DATASET_COLUMNS {
            bind_handle.add_result_column(name, &logical_type_for(context, *kind)?)?;
        }
        bind_handle.set_cardinality(DELIVERED_CAPABILITIES.len(), true)?;
        bind_handle.set_order(duckdb_neo::table_function::OrderPreservation::None)?;
        Ok(())
    }

    fn init_global_state(
        &self,
        _bind_data: &Self::BindData,
        _context: &Context,
        _column_data: InitColumnData<'_>,
    ) -> NeoResult<(Option<Self::GlobalState>, Option<usize>)> {
        Ok((
            Some(DatasetsGlobalState {
                index: Mutex::new(0),
            }),
            Some(1),
        ))
    }

    fn init_local_state(
        &self,
        _bind_data: &Self::BindData,
        _global_state: Option<&Self::GlobalState>,
        _context: &Context,
        _column_data: InitColumnData<'_>,
    ) -> NeoResult<Option<Self::LocalState>> {
        Ok(Some(()))
    }

    fn exec(
        &self,
        _bind_data: &Self::BindData,
        global_state: Option<&Self::GlobalState>,
        _local_state: Option<&mut Self::LocalState>,
        _context: &Context,
        mut output: DataChunkRef<'_>,
        _column_info: ExecColumnInfo<'_>,
    ) -> NeoResult<()> {
        let state = global_state
            .ok_or_else(|| duckdb_neo::Error::api_error("missing global state".to_string()))?;
        let mut guard = state
            .index
            .lock()
            .map_err(|_| duckdb_neo::Error::api_error("state lock poisoned".to_string()))?;

        let total = DELIVERED_CAPABILITIES.len();
        if *guard >= total {
            output.get_vector_at_mut::<String>(0)?.set_size(0)?;
            return Ok(());
        }

        let capacity = output.capacity()?;
        let to_emit = (total - *guard).min(capacity);
        let start = *guard;

        for column in 0..4usize {
            let mut vector = output.get_vector_at_mut::<String>(column)?;
            vector.set_size(to_emit)?;
            let mut writer = vector.writer()?;
            for row in 0..to_emit {
                let capability = &DELIVERED_CAPABILITIES[start + row];
                let value = match column {
                    0 => capability.dataset,
                    1 => capability.function_name,
                    2 => capability.source,
                    _ => capability.description,
                };
                writer.set(row, Some(value))?;
            }
        }

        *guard = start + to_emit;
        Ok(())
    }
}

// -------------------------------------------------------------
// Extension entrypoint
// -------------------------------------------------------------

#[duckdb_entrypoint_c_api_v2(extension_name = "duckaki", api_version = "v2.0.0")]
pub unsafe fn extension_entrypoint(extension: &Extension) -> Result<(), Box<dyn Error>> {
    TableFunctionBuilder::new(
        "aki_stock_daily",
        DailyFunc::signature(),
        PanicIsolated(DailyFunc),
    )
    .register(extension)?;
    #[cfg(feature = "delivered-eastmoney-block-trades")]
    TableFunctionBuilder::new(
        "aki_stock_block_trades",
        BlockTradesFunc::signature(),
        PanicIsolated(BlockTradesFunc),
    )
    .register(extension)?;
    TableFunctionBuilder::new(
        "aki_stock_list",
        StockListFunc::signature(),
        PanicIsolated(StockListFunc),
    )
        .register(extension)?;
    TableFunctionBuilder::new(
        "aki_datasets",
        SignatureBuilder::new(),
        PanicIsolated(DatasetsFunc),
    )
        .register(extension)?;
    Ok(())
}