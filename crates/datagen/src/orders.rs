//! The Orders dataset: the orders of a shop.
//!
//! The data is made up. It imitates the order table of a web shop: one product to an order, money
//! with two decimal places, dates, a status, a country code and now and then a note. It leaves out
//! the lines of an order, taxes, shipping costs, currencies, addresses, and every link between a
//! customer, their country and what they buy. The words of a comment are made up too
//! ([`crate::words`]), so how well they compress says little about real notes.

use crate::rng::DataRng;
use crate::words::{Zipf, sentence};
use crate::{Dataset, Kind, RowIter, Scale, WriteClock};
use base::{
    BATCH_ROWS, Batch, ColumnDef, ColumnId, ColumnType, ColumnVector, DEFAULT_BLOCK_BYTES, Result,
    TableId, TableSchema, Value,
};
use std::sync::Arc;

/// Rows in 1 MiB of raw data, measured on seeds 1 to 3 at 146.8 bytes a row.
const ROWS_PER_MIB: u64 = 7_140;

/// `order_id` rises by 1 to this much from one order to the next.
const MAX_ID_GAP: u64 = 5;

/// Customers and products are drawn by 1/rank.
const CUSTOMERS: usize = 100_000;
const PRODUCTS: usize = 20_000;
/// The id of rank `r`, from 0, is `r * step mod count + 1`, so that the frequent ones are not
/// the small numbers, which would pack into fewer bits. A step has no factor in common with its
/// count, so no two ranks share an id.
const CUSTOMER_STEP: u64 = 61_803;
const PRODUCT_STEP: u64 = 12_361;

/// Quantities from and to, and in how many orders of 1,000: mostly 1 to 5, up to 500.
const QUANTITIES: [((u64, u64), u64); 8] = [
    ((1, 1), 500),
    ((2, 2), 200),
    ((3, 3), 120),
    ((4, 4), 80),
    ((5, 5), 40),
    ((6, 20), 40),
    ((21, 100), 15),
    ((101, 500), 5),
];

/// Unit prices in cents from and to, and of how many products in 1,000.
const PRICES: [((u64, u64), u64); 4] = [
    ((100, 4_999), 600),
    ((5_000, 49_999), 300),
    ((50_000, 499_999), 90),
    ((500_000, 1_999_999), 10),
];
/// Of 1,000 products, how many have a price that ends in 99 cents.
const PRICE_ENDS_IN_99: u64 = 500;

/// The discount, a fraction in hundredths, and in how many orders of 100: none in 70.
const DISCOUNTS: [(u64, u64); 7] = [
    (0, 70),
    (5, 10),
    (10, 10),
    (15, 4),
    (20, 3),
    (25, 2),
    (50, 1),
];

const MICROS_PER_DAY: i64 = 86_400_000_000;
/// The first order date, 2023-01-01, in days since 2000-01-01.
const FIRST_DAY: i64 = 8_401;
/// The days of 2023, 2024 and 2025, over which the orders are spread.
const DAYS: i64 = 1_096;
/// The time over which the orders are placed, in microseconds.
const SPAN_MICROS: i64 = DAYS * MICROS_PER_DAY;

/// Of 1,000 orders, how many have no ship date.
const NOT_SHIPPED: u64 = 80;
/// An order ships 0 to this many days after its order date.
const MAX_SHIP_DAYS: u64 = 14;
/// An order that has not shipped was last written within this time of being placed.
const UNSHIPPED_WRITE_MICROS: u64 = 3_600_000_000;

/// The states of an order without a ship date, and in how many of 100.
const WAITING: [(&str, u64); 3] = [("pending", 40), ("paid", 30), ("cancelled", 30)];
/// The states of an order with a ship date, and in how many of 100.
const SENT: [(&str, u64); 3] = [("shipped", 10), ("delivered", 85), ("returned", 5)];

/// The countries, the most frequent first.
const COUNTRIES: [&str; 60] = [
    "US", "GB", "DE", "FR", "IN", "CA", "AU", "JP", "BR", "NL", "IT", "ES", "MX", "SE", "CH", "PL",
    "BE", "AT", "DK", "NO", "IE", "FI", "PT", "KR", "SG", "NZ", "ZA", "AE", "IL", "CZ", "TR", "AR",
    "CL", "CO", "HK", "TW", "ID", "MY", "TH", "PH", "VN", "SA", "EG", "NG", "KE", "GR", "HU", "RO",
    "UA", "BG", "HR", "SK", "SI", "LT", "LV", "EE", "LU", "IS", "PE", "UY",
];

/// Of 1,000 orders, how many have no comment.
const NO_COMMENT: u64 = 400;
const MIN_COMMENT_WORDS: u64 = 3;
const MAX_COMMENT_WORDS: u64 = 25;

/// The type of each column, in order, and whether it may be null. Column `i` has the id `i + 1`.
const COLUMNS: [(ColumnType, bool); 13] = [
    (ColumnType::I64, false),       // order_id, the key
    (ColumnType::I64, false),       // customer
    (ColumnType::I32, false),       // product
    (ColumnType::I16, false),       // quantity
    (decimal(12), false),           // unit_price
    (decimal(4), false),            // discount
    (decimal(14), false),           // total
    (ColumnType::Date, false),      // order_date
    (ColumnType::Date, true),       // ship_date
    (ColumnType::Text, false),      // status
    (ColumnType::Text, false),      // country
    (ColumnType::Text, true),       // comment
    (ColumnType::Timestamp, false), // updated
];
const UPDATED: ColumnId = ColumnId(13);

/// A decimal with two places.
const fn decimal(precision: u8) -> ColumnType {
    ColumnType::Decimal {
        precision,
        scale: 2,
    }
}

/// The orders of a shop.
pub struct Orders;

impl Dataset for Orders {
    fn name(&self) -> &str {
        "orders"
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
            key: vec![ColumnId(1)],
            key_desc: Vec::new(),
            domain_column: None,
            block_bytes: DEFAULT_BLOCK_BYTES,
        })
    }

    fn clock(&self, scale: Scale) -> Option<WriteClock> {
        let rows = i64::try_from(rows_at(scale)).unwrap_or(i64::MAX);
        Some(WriteClock {
            column: UPDATED,
            start_micros: FIRST_DAY * MICROS_PER_DAY,
            tick_micros: (SPAN_MICROS * 10 / rows.max(1)).max(1),
        })
    }

    fn rows(&self, seed: u64, scale: Scale) -> Result<RowIter<'_>> {
        let mut orders = Generator::new(seed, rows_at(scale));
        Ok(Box::new(std::iter::from_fn(move || orders.batch())))
    }
}

fn rows_at(scale: Scale) -> u64 {
    scale.0.saturating_mul(ROWS_PER_MIB)
}

/// One of the items, each as often as its weight says.
fn weighted<T: Copy + Default>(rng: &mut DataRng, items: &[(T, u64)]) -> T {
    let mut at = rng.below(items.iter().map(|&(_, weight)| weight).sum());
    let mut picked = T::default();
    for &(item, weight) in items {
        picked = item;
        if at < weight {
            break;
        }
        at -= weight;
    }
    picked
}

/// A number of one of the ranges, each range as often as its weight says.
fn from_ranges(rng: &mut DataRng, ranges: &[((u64, u64), u64)]) -> u64 {
    let (from, to) = weighted(rng, ranges);
    from + rng.below(to - from + 1)
}

/// The rows of one seed and scale, a batch at a time. It holds the same memory whatever the scale.
struct Generator {
    rng: DataRng,
    customers: Zipf,
    products: Zipf,
    countries: Zipf,
    /// The unit price of each product in cents, by the product's rank.
    prices: Vec<u64>,
    rows: u64,
    next: u64,
    order_id: i64,
}

impl Generator {
    fn new(seed: u64, rows: u64) -> Generator {
        let mut rng = DataRng::new(seed, "orders prices", 0);
        let prices = (0..PRODUCTS).map(|_| {
            let cents = from_ranges(&mut rng, &PRICES);
            if rng.chance(PRICE_ENDS_IN_99, 1_000) {
                cents - cents % 100 + 99
            } else {
                cents
            }
        });
        Generator {
            prices: prices.collect(),
            rng: DataRng::new(seed, "orders", 0),
            customers: Zipf::new(CUSTOMERS),
            products: Zipf::new(PRODUCTS),
            countries: Zipf::new(COUNTRIES.len()),
            rows,
            next: 0,
            order_id: 0,
        }
    }

    fn batch(&mut self) -> Option<Result<Batch>> {
        let count = (self.rows - self.next).min(BATCH_ROWS as u64) as usize;
        if count == 0 {
            return None;
        }
        let mut columns: Vec<_> = COLUMNS
            .iter()
            .map(|&(ty, _)| ColumnVector::new(ty))
            .collect();
        for _ in 0..count {
            for (column, value) in columns.iter_mut().zip(self.row()) {
                if let Err(error) = column.push(&value) {
                    self.next = self.rows;
                    return Some(Err(error));
                }
            }
        }
        Some(Ok(Batch {
            rows: count,
            columns,
            selection: None,
        }))
    }

    /// The next order, its values in the order of [`COLUMNS`].
    fn row(&mut self) -> [Value; 13] {
        let rng = &mut self.rng;
        self.order_id += 1 + rng.below(MAX_ID_GAP) as i64;
        let id = |rank: usize, step: u64, count: usize| rank as u64 * step % count as u64 + 1;
        let customer = id(self.customers.sample(rng), CUSTOMER_STEP, CUSTOMERS);
        let rank = self.products.sample(rng);
        let product = id(rank, PRODUCT_STEP, PRODUCTS);
        let unit_price = self.prices.get(rank).copied().unwrap_or_default();
        let quantity = from_ranges(rng, &QUANTITIES);
        let discount = weighted(rng, &DISCOUNTS);
        // Exact: the product is in ten-thousandths, and half a cent or more rounds up.
        let total = (unit_price * quantity * (100 - discount) + 50) / 100;

        // The orders are placed evenly over the three years, so their dates rise with their ids.
        let elapsed = u128::from(self.next) * SPAN_MICROS as u128 / u128::from(self.rows);
        let ordered_at = FIRST_DAY * MICROS_PER_DAY + elapsed as i64;
        let order_date = ordered_at / MICROS_PER_DAY;
        let ship_date = (!rng.chance(NOT_SHIPPED, 1_000))
            .then(|| order_date + rng.below(MAX_SHIP_DAYS + 1) as i64);
        let status = weighted(rng, if ship_date.is_some() { &SENT } else { &WAITING });
        let country = COUNTRIES.get(self.countries.sample(rng)).copied();
        let comment = if rng.chance(NO_COMMENT, 1_000) {
            Value::Null
        } else {
            let words = MIN_COMMENT_WORDS + rng.below(MAX_COMMENT_WORDS - MIN_COMMENT_WORDS + 1);
            Value::Text(sentence(rng, words as usize).into())
        };
        // The last write: on the day the order shipped, or soon after it was placed.
        let updated = match ship_date {
            Some(day) => {
                let earliest = ordered_at.max(day * MICROS_PER_DAY);
                let left = (day + 1) * MICROS_PER_DAY - earliest;
                earliest + rng.below(left as u64) as i64
            }
            None => ordered_at + rng.below(UNSHIPPED_WRITE_MICROS) as i64,
        };
        self.next += 1;

        [
            Value::I64(self.order_id),
            Value::I64(customer as i64),
            Value::I32(product as i32),
            Value::I16(quantity as i16),
            Value::Decimal(i128::from(unit_price)),
            Value::Decimal(i128::from(discount)),
            Value::Decimal(i128::from(total)),
            Value::Date(order_date as i32),
            ship_date.map_or(Value::Null, |day| Value::Date(day as i32)),
            Value::Text(status.into()),
            Value::Text(country.unwrap_or_default().into()),
            comment,
            Value::Timestamp(updated),
        ]
    }
}
