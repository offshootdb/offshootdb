//! The Events dataset: readings of sensors.
//!
//! The data is made up. It imitates a fleet of devices that report every 10 seconds, with clocks
//! that are a little off and stretches without a signal: slow readings that wander, a battery that
//! runs down, one noisy raw signal and a status code. It leaves out different kinds of device, any
//! link between readings or between devices, the course of a day or a season, readings that
//! arrive late or twice, and faults that last.

use crate::rng::DataRng;
use crate::{Dataset, Kind, RowIter, Scale, WriteClock};
use base::{
    BATCH_ROWS, Batch, ColumnDef, ColumnId, ColumnType, ColumnVector, DEFAULT_BLOCK_BYTES, Result,
    TableId, TableSchema, Value,
};
use std::sync::Arc;

/// Rows in 1 MiB of raw data, measured on seeds 1 to 3 at 45.9 bytes a row.
const ROWS_PER_MIB: u64 = 22_860;

/// The devices, whatever the scale: more data means longer histories.
const DEVICES: u64 = 5_000;

/// The first readings are taken from 2026-01-01, in microseconds since 2000-01-01.
const START_MICROS: i64 = 9_497 * 86_400_000_000;
/// A device reads this often.
const PERIOD_MICROS: i64 = 10_000_000;
/// A reading is stamped up to this many milliseconds late.
const MAX_JITTER_MILLIS: u64 = 200;
/// After one reading in this many a device is offline ...
const OFFLINE_ONE_IN: u64 = 2_000;
/// ... for 1 to this many periods: up to an hour.
const MAX_OFFLINE_PERIODS: u64 = 360;

/// Temperature in tenths of a degree: where it starts, its largest step either way, its range.
const TEMPERATURE_START: (i64, i64) = (150, 300);
const TEMPERATURE_STEP: u64 = 2;
const TEMPERATURE_RANGE: (i64, i64) = (-400, 850);
/// Humidity in hundredths of a percent.
const HUMIDITY_START: (i64, i64) = (3_000, 7_000);
const HUMIDITY_STEP: u64 = 20;
const HUMIDITY_RANGE: (i64, i64) = (0, 10_000);
/// The battery in thousandths of a volt. It loses one after a reading in this many.
const VOLTAGE_START: (i64, i64) = (3_200, 3_300);
const VOLTAGE_FALL_ONE_IN: u64 = 50;
const VOLTAGE_FLOOR: i64 = 2_000;

/// Of 1,000 readings of a sensor, how many are missing.
const NULL_PER_1000: u64 = 5;
/// Of 10,000 raw readings, how many are not a number.
const NAN_PER_10_000: u64 = 1;
/// Of 100 rows, how many have a status that is not 0, and the codes there are.
const FAULTS_PER_100: u64 = 1;
const FAULT_CODES: u64 = 4;

/// The type of each column, in order, and whether it may be null. Column `i` has the id `i + 1`.
const COLUMNS: [(ColumnType, bool); 7] = [
    (ColumnType::I64, false),       // device, first of the key
    (ColumnType::Timestamp, false), // ts, second of the key
    (ColumnType::F64, true),        // temperature
    (ColumnType::F64, true),        // humidity
    (ColumnType::F32, true),        // voltage
    (ColumnType::F64, true),        // raw
    (ColumnType::I16, false),       // status
];
const TS: ColumnId = ColumnId(2);

/// Readings of sensors.
pub struct Events;

impl Dataset for Events {
    fn name(&self) -> &str {
        "events"
    }

    fn kind(&self) -> Kind {
        Kind::Table
    }

    fn is_real(&self) -> bool {
        false
    }

    fn schema(&self) -> Arc<TableSchema> {
        let columns = (1..).zip(COLUMNS).map(|(id, (ty, nullable))| ColumnDef {
            id: ColumnId(id),
            ty,
            nullable,
            missing: None,
        });
        Arc::new(TableSchema {
            table: TableId(1_000),
            version: 1,
            columns: columns.collect(),
            key: vec![ColumnId(1), TS],
            key_desc: Vec::new(),
            domain_column: None,
            block_bytes: DEFAULT_BLOCK_BYTES,
        })
    }

    fn clock(&self, _scale: Scale) -> Option<WriteClock> {
        Some(WriteClock {
            column: TS,
            start_micros: START_MICROS,
            // All devices read at the same pace: this long holds 10 readings at any scale.
            tick_micros: PERIOD_MICROS * 10 / DEVICES as i64,
        })
    }

    fn rows(&self, seed: u64, scale: Scale) -> Result<RowIter<'_>> {
        let rows = scale.0.saturating_mul(ROWS_PER_MIB);
        let mut events = Generator {
            seed,
            rows,
            next_device: 0,
            device: None,
        };
        Ok(Box::new(std::iter::from_fn(move || events.batch())))
    }
}

/// A number from `from` to `to`.
fn between(rng: &mut DataRng, (from, to): (i64, i64)) -> i64 {
    from + rng.below((to - from + 1) as u64) as i64
}

/// `value` moved by at most `step` either way, and kept in `range`.
fn walk(rng: &mut DataRng, value: i64, step: u64, range: (i64, i64)) -> i64 {
    let step = step as i64;
    (value + between(rng, (-step, step))).clamp(range.0, range.1)
}

/// A number from 0 up to but not 1, with all 53 bits of an `f64` drawn.
fn unit(rng: &mut DataRng) -> f64 {
    (rng.next_u64() >> 11) as f64 / (1_u64 << 53) as f64
}

/// Where one device is in its history. Each has random numbers of its own.
struct Device {
    rng: DataRng,
    id: i64,
    left: u64,
    /// When the next reading is due.
    due: i64,
    temperature: i64,
    humidity: i64,
    millivolts: i64,
}

impl Device {
    /// Device `index`, from 0, with `left` readings.
    fn new(seed: u64, index: u64, left: u64) -> Device {
        let mut rng = DataRng::new(seed, "events", index);
        // Devices were not all switched on in the same millisecond.
        let phase = rng.below(PERIOD_MICROS as u64 / 1_000) as i64 * 1_000;
        Device {
            id: index as i64 + 1,
            left,
            due: START_MICROS + phase,
            temperature: between(&mut rng, TEMPERATURE_START),
            humidity: between(&mut rng, HUMIDITY_START),
            millivolts: between(&mut rng, VOLTAGE_START),
            rng,
        }
    }

    /// The next reading, its values in the order of [`COLUMNS`].
    fn row(&mut self) -> [Value; 7] {
        let rng = &mut self.rng;
        let ts = self.due + rng.below(MAX_JITTER_MILLIS + 1) as i64 * 1_000;
        self.due += PERIOD_MICROS;
        if rng.chance(1, OFFLINE_ONE_IN) {
            self.due += (1 + rng.below(MAX_OFFLINE_PERIODS)) as i64 * PERIOD_MICROS;
        }
        self.left -= 1;

        self.temperature = walk(rng, self.temperature, TEMPERATURE_STEP, TEMPERATURE_RANGE);
        self.humidity = walk(rng, self.humidity, HUMIDITY_STEP, HUMIDITY_RANGE);
        if rng.chance(1, VOLTAGE_FALL_ONE_IN) {
            self.millivolts = (self.millivolts - 1).max(VOLTAGE_FLOOR);
        }
        let temperature = self.temperature as f64 / 10.0;
        let mut raw = temperature + (unit(rng) - 0.5);
        if rng.chance(NAN_PER_10_000, 10_000) {
            raw = f64::NAN;
        }
        let status = if rng.chance(FAULTS_PER_100, 100) {
            1 + rng.below(FAULT_CODES) as i16
        } else {
            0
        };
        // Drawn for every reading, so that a missing one moves nothing else.
        let mut or_null = |value| {
            if rng.chance(NULL_PER_1000, 1_000) {
                Value::Null
            } else {
                value
            }
        };
        [
            Value::I64(self.id),
            Value::Timestamp(ts),
            or_null(Value::F64(temperature)),
            or_null(Value::F64(self.humidity as f64 / 100.0)),
            or_null(Value::F32(self.millivolts as f32 / 1000.0)),
            or_null(Value::F64(raw)),
            Value::I16(status),
        ]
    }
}

/// The rows of one seed and scale, device after device. It holds one device and one batch.
struct Generator {
    seed: u64,
    rows: u64,
    next_device: u64,
    device: Option<Device>,
}

impl Generator {
    /// The next row, `None` after the last of the last device.
    fn row(&mut self) -> Option<[Value; 7]> {
        while self.device.as_ref().is_none_or(|device| device.left == 0) {
            if self.next_device == DEVICES {
                return None;
            }
            // The rows that do not go round are given to the first devices, one each.
            let extra = u64::from(self.next_device < self.rows % DEVICES);
            let left = self.rows / DEVICES + extra;
            self.device = Some(Device::new(self.seed, self.next_device, left));
            self.next_device += 1;
        }
        self.device.as_mut().map(Device::row)
    }

    fn batch(&mut self) -> Option<Result<Batch>> {
        let mut columns: Vec<_> = COLUMNS
            .iter()
            .map(|&(ty, _)| ColumnVector::new(ty))
            .collect();
        let mut rows = 0;
        while rows < BATCH_ROWS {
            let Some(row) = self.row() else { break };
            for (column, value) in columns.iter_mut().zip(row) {
                if let Err(error) = column.push(&value) {
                    self.next_device = DEVICES;
                    self.device = None;
                    return Some(Err(error));
                }
            }
            rows += 1;
        }
        (rows > 0).then_some(Ok(Batch {
            rows,
            columns,
            selection: None,
        }))
    }
}
