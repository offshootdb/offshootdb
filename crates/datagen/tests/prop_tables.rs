//! Properties of the Orders, Events and Embeddings datasets.

use base::keyenc::encode_key;
use base::{BATCH_ROWS, Batch, ColumnData, ColumnId, Value};
use datagen::embeddings::Embeddings;
use datagen::events::Events;
use datagen::fingerprint::Fingerprint;
use datagen::orders::Orders;
use datagen::{Dataset, Kind, Scale, raw_bytes};
use std::collections::{BTreeMap, BTreeSet};
use testkit::for_each_seed;

const SEEDS: u64 = 5;
const MICROS_PER_DAY: i64 = 86_400_000_000;

fn all() -> [&'static dyn Dataset; 3] {
    [&Orders, &Events, &Embeddings]
}

/// Walks every row. It checks that every batch but the last is full, that none is empty or has a
/// selection, that the columns are those of the schema and that the keys rise strictly. Returns the
/// raw bytes and the number of rows.
fn walk(
    dataset: &dyn Dataset,
    seed: u64,
    scale: Scale,
    each: &mut dyn FnMut(&[Value]),
) -> (u64, u64) {
    let schema = dataset.schema();
    assert_eq!(schema.validate(), Ok(()));
    let in_key: Vec<_> = schema
        .key
        .iter()
        .map(|id| schema.columns.iter().position(|c| c.id == *id).unwrap())
        .collect();
    let (mut bytes, mut rows, mut short) = (0, 0, false);
    let (mut last, mut key) = (Vec::new(), Vec::new());
    for batch in dataset.rows(seed, scale).unwrap() {
        let batch: Batch = batch.unwrap();
        assert!(!short, "only the last batch may be short");
        assert!(batch.rows > 0 && batch.rows <= BATCH_ROWS);
        short = batch.rows < BATCH_ROWS;
        assert!(batch.selection.is_none());
        assert_eq!(batch.columns.len(), schema.columns.len());
        for (column, def) in batch.columns.iter().zip(&schema.columns) {
            assert_eq!(column.len(), batch.rows);
            assert!(def.nullable || column.validity.is_none(), "{:?}", def.id);
        }
        bytes += raw_bytes(&batch);
        for row in 0..batch.rows {
            let values: Vec<_> = batch.columns.iter().map(|c| c.get(row).unwrap()).collect();
            let in_key: Vec<_> = in_key.iter().map(|&at| values[at].clone()).collect();
            key.clear();
            encode_key(&in_key, &schema.key_desc, &mut key).unwrap();
            assert!(rows == 0 || key > last, "row {rows}: the key does not rise");
            std::mem::swap(&mut last, &mut key);
            each(&values);
            rows += 1;
        }
    }
    (bytes, rows)
}

fn fingerprint(dataset: &dyn Dataset, seed: u64) -> String {
    let mut fingerprint = Fingerprint::new();
    for batch in dataset.rows(seed, Scale(1)).unwrap() {
        fingerprint.add_batch(&batch.unwrap()).unwrap();
    }
    format!("{:016x}", fingerprint.finish())
}

/// CI runs this on three platforms: the data is the same on each.
#[test]
fn the_rows_of_seeds_1_2_and_3_never_change() {
    let found = all().map(|d| (d.name(), [1, 2, 3].map(|seed| fingerprint(d, seed))));
    // Recorded from this code. A change here changes a generated dataset.
    let recorded = [
        (
            "orders",
            ["66557afdbdaf7310", "c4210cbf04ea0f30", "d0df9169c2c0335e"],
        ),
        (
            "events",
            ["26b769a1ab2dc06c", "99a2f8fc250b435b", "02e40d0b9978d3b5"],
        ),
        (
            "embeddings",
            ["651f518224e1ead5", "3f4bad2f5fd7cc9f", "10b39c5bf07fa85f"],
        ),
    ];
    let recorded = recorded.map(|(name, three)| (name, three.map(str::to_owned)));
    assert_eq!(found, recorded);
}

#[test]
fn keys_rise_batches_are_full_and_the_size_is_as_asked() {
    for_each_seed(SEEDS, |seed| {
        for dataset in all() {
            let (bytes, _) = walk(dataset, seed, Scale(1), &mut |_| {});
            let mib = bytes as f64 / f64::from(1 << 20);
            assert!((0.8..=1.2).contains(&mib), "{}: {mib} MiB", dataset.name());
        }
    });
    for dataset in all() {
        let (bytes, _) = walk(dataset, 1, Scale(8), &mut |_| {});
        let mib = bytes as f64 / f64::from(1 << 20);
        assert!((6.4..=9.6).contains(&mib), "{}: {mib} MiB", dataset.name());
    }
}

#[test]
fn the_same_seed_gives_the_same_rows_and_another_seed_others() {
    for dataset in all() {
        let first = fingerprint(dataset, 7);
        assert_eq!(first, fingerprint(dataset, 7), "{}", dataset.name());
        assert_ne!(first, fingerprint(dataset, 8), "{}", dataset.name());
    }
}

#[test]
fn a_scale_of_zero_gives_no_rows() {
    for dataset in all() {
        assert_eq!(dataset.rows(1, Scale(0)).unwrap().count(), 0);
        assert!(dataset.clock(Scale(0)).is_none_or(|c| c.tick_micros >= 1));
    }
}

#[test]
fn the_datasets_say_what_they_are() {
    let said = all().map(|d| (d.name(), d.kind(), d.is_real()));
    let want = [
        ("orders", Kind::Table, false),
        ("events", Kind::Table, false),
        ("embeddings", Kind::Vectors, false),
    ];
    assert_eq!(said, want);
    assert_eq!(Embeddings.clock(Scale(8)), None);
}

fn int(value: &Value) -> i64 {
    match value {
        Value::I16(v) => i64::from(*v),
        Value::I32(v) | Value::Date(v) => i64::from(*v),
        Value::I64(v) | Value::Timestamp(v) => *v,
        other => panic!("not a whole number: {other:?}"),
    }
}

fn decimal(value: &Value) -> i128 {
    match value {
        Value::Decimal(v) => *v,
        other => panic!("not a decimal: {other:?}"),
    }
}

fn text(value: &Value) -> &str {
    match value {
        Value::Text(v) => v,
        other => panic!("not a text: {other:?}"),
    }
}

/// `count` of `of` is within `slack` of `want`.
fn about(count: u64, of: u64, want: f64, slack: f64, what: &str) {
    let share = count as f64 / of as f64;
    assert!((share - want).abs() <= slack, "{what}: {share}, not {want}");
}

#[test]
fn every_total_is_the_price_times_the_quantity_less_the_discount_rounded_half_up() {
    for_each_seed(SEEDS, |seed| {
        let (mut halves, mut rows) = (0u64, 0u64);
        walk(&Orders, seed, Scale(2), &mut |row| {
            let (quantity, price) = (i128::from(int(&row[3])), decimal(&row[4]));
            let (discount, total) = (decimal(&row[5]), decimal(&row[6]));
            // In ten-thousandths, and in hundredths rounded half up.
            let exact = price * quantity * (100 - discount);
            let rounded = exact / 100 + i128::from(exact % 100 >= 50);
            assert_eq!(total, rounded, "{quantity} at {price} less {discount}");
            halves += u64::from(exact % 100 == 50);
            rows += 1;
        });
        // The rule for halves was tried, too.
        assert!(halves > 0, "no half of a cent in {rows} orders");
    });
}

#[test]
fn orders_have_the_shape_that_is_said() {
    let (mut rows, mut id, mut date) = (0u64, 0, i64::MIN);
    let mut customers = BTreeMap::new();
    let mut prices = BTreeMap::new();
    let (mut small, mut undiscounted, mut unshipped, mut uncommented) = (0, 0, 0, 0);
    let (mut statuses, mut countries) = (BTreeSet::new(), BTreeSet::new());
    let mut dates = (i64::MAX, i64::MIN);
    let clock = Orders.clock(Scale(8)).unwrap();
    assert_eq!(clock.column, ColumnId(13));
    let (_, total_rows) = walk(&Orders, 1, Scale(8), &mut |row| {
        let next = int(&row[0]);
        assert!((1..=5).contains(&(next - id)), "gap {}", next - id);
        id = next;
        let (customer, product, quantity) = (int(&row[1]), int(&row[2]), int(&row[3]));
        assert!((1..=100_000).contains(&customer));
        assert!((1..=20_000).contains(&product));
        assert!((1..=500).contains(&quantity));
        *customers.entry(customer).or_insert(0u64) += 1;
        small += u64::from(quantity <= 5);
        let price = decimal(&row[4]);
        assert!((100..=1_999_999).contains(&price));
        assert_eq!(*prices.entry(product).or_insert(price), price, "{product}");
        let discount = decimal(&row[5]);
        assert!([0, 5, 10, 15, 20, 25, 50].contains(&discount));
        undiscounted += u64::from(discount == 0);

        let ordered = int(&row[7]);
        assert!(ordered >= date, "order dates rise with order_id");
        date = ordered;
        dates = (dates.0.min(ordered), dates.1.max(ordered));
        let updated = int(&row[12]);
        assert!(updated >= clock.start_micros);
        let status = text(&row[9]);
        match &row[8] {
            Value::Null => {
                unshipped += 1;
                assert!(["pending", "paid", "cancelled"].contains(&status));
                assert!((updated - ordered * MICROS_PER_DAY) / MICROS_PER_DAY <= 1);
            }
            shipped => {
                let days = int(shipped) - ordered;
                assert!((0..=14).contains(&days), "{days} days");
                assert!(["shipped", "delivered", "returned"].contains(&status));
                assert_eq!(updated / MICROS_PER_DAY, int(shipped));
            }
        }
        statuses.insert(status.to_owned());
        countries.insert(text(&row[10]).to_owned());
        match &row[11] {
            Value::Null => uncommented += 1,
            comment => {
                let words = text(comment).split(' ').count();
                assert!((3..=25).contains(&words), "{words} words");
            }
        }
        rows += 1;
    });
    assert_eq!(rows, total_rows);
    about(small, rows, 0.94, 0.01, "quantities of 1 to 5");
    about(undiscounted, rows, 0.70, 0.01, "no discount");
    about(unshipped, rows, 0.08, 0.01, "no ship date");
    about(uncommented, rows, 0.40, 0.01, "no comment");
    assert_eq!((statuses.len(), countries.len()), (6, 60));
    // 2023-01-01 to 2025-12-31, in days since 2000.
    assert_eq!(dates, (8_401, 8_401 + 1_095));
    // Customers follow 1/rank: the first comes about twice as often as the second.
    let mut counts: Vec<_> = customers.values().copied().collect();
    counts.sort_unstable_by(|a, b| b.cmp(a));
    let ratio = counts[0] as f64 / counts[1] as f64;
    assert!(
        (1.8..=2.2).contains(&ratio),
        "{counts:?}",
        counts = &counts[..3]
    );
}

fn float(value: &Value) -> f64 {
    match value {
        Value::F64(v) => *v,
        Value::F32(v) => f64::from(*v),
        other => panic!("not a float: {other:?}"),
    }
}

#[test]
fn events_have_nulls_nans_gaps_and_walks() {
    for_each_seed(SEEDS, |seed| {
        let mut before: Option<Vec<Value>> = None;
        let (mut nans, mut faults, mut gaps) = (0u64, 0u64, 0u64);
        let mut nulls = [0u64; 4];
        let mut devices = BTreeSet::new();
        let clock = Events.clock(Scale(8)).unwrap();
        assert_eq!((clock.column, clock.tick_micros), (ColumnId(2), 20_000));
        let (_, rows) = walk(&Events, seed, Scale(8), &mut |row| {
            let (device, ts) = (int(&row[0]), int(&row[1]));
            assert!((1..=5_000).contains(&device));
            devices.insert(device);
            assert!(ts >= clock.start_micros);
            for (column, count) in nulls.iter_mut().enumerate() {
                *count += u64::from(row[2 + column] == Value::Null);
            }
            if let Value::F64(raw) = row[5] {
                if raw.is_nan() {
                    nans += 1;
                } else if row[2] != Value::Null {
                    assert!((raw - float(&row[2])).abs() <= 0.5 + 1e-9);
                }
            }
            let status = int(&row[6]);
            assert!((0..=4).contains(&status));
            faults += u64::from(status != 0);
            // In tenths, hundredths and thousandths.
            for (at, unit) in [(2, 10.0), (3, 100.0)] {
                if row[at] != Value::Null {
                    let value = float(&row[at]);
                    assert_eq!((value * unit).round() / unit, value);
                }
            }
            if let Value::F32(volts) = row[4] {
                assert_eq!((volts * 1000.0).round() / 1000.0, volts);
            }
            if let Some(last) = &before
                && last[0] == row[0]
            {
                // Ten seconds, or a whole number of them, give or take the jitter.
                let step = ts - int(&last[1]);
                let periods = (step + 5_000_000) / 10_000_000;
                assert!(periods >= 1 && (step - periods * 10_000_000).abs() <= 200_000);
                gaps += u64::from(periods > 1);
                for (at, largest) in [(2, 0.2), (3, 0.2)] {
                    if row[at] != Value::Null && last[at] != Value::Null {
                        let moved = (float(&row[at]) - float(&last[at])).abs();
                        assert!(moved <= largest + 1e-9, "column {at} moved {moved}");
                    }
                }
                if row[4] != Value::Null && last[4] != Value::Null {
                    assert!(float(&row[4]) <= float(&last[4]), "the voltage rose");
                }
            }
            before = Some(row.to_vec());
        });
        assert_eq!(devices.len(), 5_000);
        assert!(nans > 0, "no NaN");
        assert!(gaps > 0, "no gap");
        for count in nulls {
            about(count, rows, 0.005, 0.002, "null readings");
        }
        about(nans, rows, 0.0001, 0.0001, "NaN");
        about(faults, rows, 0.01, 0.003, "status that is not 0");
    });
}

#[test]
fn more_events_are_longer_histories_not_more_devices() {
    for scale in [1, 3] {
        let mut readings = BTreeMap::new();
        walk(&Events, 1, Scale(scale), &mut |row| {
            *readings.entry(int(&row[0])).or_insert(0u64) += 1;
        });
        assert_eq!(readings.len(), 5_000);
        let (least, most) = (readings.values().min(), readings.values().max());
        assert!(most.unwrap() - least.unwrap() <= 1, "shared evenly");
    }
}

#[test]
fn every_embedding_has_length_1() {
    for_each_seed(SEEDS, |seed| {
        let mut id = 0;
        for batch in Embeddings.rows(seed, Scale(2)).unwrap() {
            let batch = batch.unwrap();
            let ColumnData::Vector { dims, values } = &batch.columns[1].data else {
                panic!("not a vector column");
            };
            assert_eq!(*dims, 1_536);
            for vector in values.as_chunks::<1_536>().0 {
                let squares: f64 = vector.iter().map(|&v| f64::from(v).powi(2)).sum();
                assert!((squares.sqrt() - 1.0).abs() <= 1e-4, "{}", squares.sqrt());
                assert!(vector.iter().any(|&v| v > 0.0) && vector.iter().any(|&v| v < 0.0));
            }
            for row in 0..batch.rows {
                id += 1;
                assert_eq!(batch.columns[0].get(row).unwrap(), Value::I64(id));
            }
        }
        assert_eq!(id, 2 * 170);
    });
}
