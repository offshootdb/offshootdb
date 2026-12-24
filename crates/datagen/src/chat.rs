//! The Chat dataset (M04-S2): chat messages of many tenants.
//!
//! **This data is made up.** No word of it comes from a conversation, a person or a model.
//!
//! It imitates what in real chat logs matters for compression: a few tenants that hold most of the
//! rows, system prompts repeated unchanged at the start of sessions, stock phrases, roles, ids and
//! times that repeat or rise, answers with code and lists, one line replies from tools, and now
//! and then an empty message or a pasted document.
//!
//! It leaves out the grammar and the topics of real language: the words are syllables drawn by
//! Zipf's law, so a session does not keep to a subject. It has no message that quotes or rewrites
//! an earlier one, no edits or retries, no emoji, no markup but code fences, lists and headings,
//! and no hours of the day or days of the week that are busier than others.
//!
//! So a result on this data must always be shown beside a result on a real dataset.
//!
//! The first half of this file is also what [`crate::toolcalls`] is made with.

use crate::rng::DataRng;
use crate::words::{Zipf, draw, non_ascii_word};
use crate::{Dataset, Kind, RowIter, Scale, WriteClock};
use base::{
    BATCH_ROWS, Batch, ColumnDef, ColumnId, ColumnType, ColumnVector, DEFAULT_BLOCK_BYTES, Error,
    Result, TableId, TableSchema, Value,
};
use std::fmt::Write as _;
use std::sync::Arc;

// ---- Shared with the tool calls dataset ----

/// Where the sessions and runs start: 2026-01-01T00:00:00Z, in microseconds since 2000-01-01.
pub(crate) const FIRST_START_MICROS: i64 = 820_540_800_000_000;

/// How long after [`FIRST_START_MICROS`] the last session or run may start: 180 days.
pub(crate) const SPAN_MICROS: i64 = 180 * MICROS_PER_DAY;

const MICROS_PER_DAY: i64 = 86_400_000_000;

/// 2000-01-01 in microseconds since 1970-01-01, the epoch of a version 7 UUID.
const YEAR_2000_UNIX_MICROS: i64 = 946_684_800_000_000;

/// The rows of a scale, at `per_mib` rows for each MiB of raw data.
pub(crate) fn rows_of(scale: Scale, per_mib: u64) -> Result<u64> {
    scale.0.checked_mul(per_mib).ok_or_else(|| {
        Error::InvalidArgument(format!(
            "a scale of {} MiB is more rows than we count",
            scale.0
        ))
    })
}

/// A clock on `column` whose tick is the time in which 10 of `rows` rows are written when they
/// are spread evenly over [`SPAN_MICROS`].
pub(crate) fn clock_on(column: ColumnId, rows: u64) -> WriteClock {
    let tick = i128::from(SPAN_MICROS) * 10 / i128::from(rows.max(1));
    WriteClock {
        column,
        start_micros: FIRST_START_MICROS,
        tick_micros: i64::try_from(tick).unwrap_or(i64::MAX).max(1),
    }
}

/// The schema of table `table`: columns numbered from 1 in this order, of which the first three
/// are the key.
pub(crate) fn schema_of(table: u32, columns: &[(ColumnType, bool)]) -> Arc<TableSchema> {
    let columns = columns.iter().zip(1..);
    Arc::new(TableSchema {
        table: TableId(table),
        version: 1,
        columns: columns
            .map(|(&(ty, nullable), id)| ColumnDef {
                id: ColumnId(id),
                ty,
                nullable,
                missing: None,
            })
            .collect(),
        key: vec![ColumnId(1), ColumnId(2), ColumnId(3)],
        key_desc: Vec::new(),
        domain_column: None,
        block_bytes: DEFAULT_BLOCK_BYTES,
    })
}

/// What gives the rows of a dataset one at a time.
pub(crate) trait RowSource: Send {
    /// Adds the next row to the columns, which are those of the schema, or says that there is no
    /// more.
    fn next_row(&mut self, columns: &mut [ColumnVector]) -> Result<bool>;
}

/// Batches of [`BATCH_ROWS`] rows, the last one of the rows that are left.
pub(crate) struct Batches<S> {
    schema: Arc<TableSchema>,
    source: S,
    done: bool,
}

impl<S: RowSource> Batches<S> {
    pub(crate) fn new(schema: Arc<TableSchema>, source: S) -> Batches<S> {
        Batches {
            schema,
            source,
            done: false,
        }
    }
}

impl<S: RowSource> Iterator for Batches<S> {
    type Item = Result<Batch>;

    fn next(&mut self) -> Option<Result<Batch>> {
        if self.done {
            return None;
        }
        let columns = self.schema.columns.iter();
        let mut columns: Vec<_> = columns.map(|c| ColumnVector::new(c.ty)).collect();
        let mut rows = 0;
        while rows < BATCH_ROWS {
            match self.source.next_row(&mut columns) {
                Ok(true) => rows += 1,
                Ok(false) => {
                    self.done = true;
                    break;
                }
                Err(error) => {
                    self.done = true;
                    return Some(Err(error));
                }
            }
        }
        (rows > 0).then_some(Ok(Batch {
            rows,
            columns,
            selection: None,
        }))
    }
}

/// Adds one value to each column.
pub(crate) fn push_values(columns: &mut [ColumnVector], values: &[Value]) -> Result<()> {
    for (column, value) in columns.iter_mut().zip(values) {
        column.push(value)?;
    }
    Ok(())
}

/// A number from `lo` to `hi`, both included.
pub(crate) fn between(rng: &mut DataRng, (lo, hi): (u64, u64)) -> u64 {
    lo + rng.below(hi - lo + 1)
}

/// A number from `lo` to `hi` that is more often near `lo`: the lesser of two. Its mean is a
/// third of the way from `lo` to `hi`.
fn skewed(rng: &mut DataRng, range: (u64, u64)) -> u64 {
    between(rng, range).min(between(rng, range))
}

/// The value at `point / 2^32` of a distribution given by its quantiles, which are evenly spaced,
/// do not fall, and are joined by straight lines.
pub(crate) fn quantile(points: &[u64], point: u32) -> u64 {
    let scaled = u64::from(point) * (points.len() as u64 - 1);
    let (at, within) = ((scaled >> 32) as usize, scaled & u64::from(u32::MAX));
    points[at] + (((points[at + 1] - points[at]) * within) >> 32)
}

/// Points for [`quantile`] that lie evenly: each is the golden ratio past the one before, from a
/// random start, so that any run of them has close to the mean of the distribution. It keeps the
/// size of a small dataset near its scale when a few values are very large.
pub(crate) struct Walk(u32);

impl Walk {
    pub(crate) fn new(rng: &mut DataRng) -> Walk {
        Walk((rng.next_u64() >> 32) as u32)
    }

    pub(crate) fn step(&mut self) -> u32 {
        // 2^32 divided by the golden ratio.
        self.0 = self.0.wrapping_add(0x9E37_79B9);
        self.0
    }
}

/// Deals its cards in a random order and then begins again, so that in every round a rare card
/// comes exactly as often as it is in the deck.
pub(crate) struct Deck<T> {
    cards: Vec<T>,
    left: usize,
    rng: DataRng,
}

impl<T: Copy> Deck<T> {
    /// A deck of `count` cards of each kind.
    pub(crate) fn new(rng: DataRng, counts: &[(T, usize)]) -> Deck<T> {
        let cards = counts.iter();
        let cards = cards.flat_map(|&(card, count)| std::iter::repeat_n(card, count));
        Deck {
            cards: cards.collect(),
            left: 0,
            rng,
        }
    }

    pub(crate) fn draw(&mut self) -> T {
        if self.left == 0 {
            self.left = self.cards.len();
        }
        let at = self.rng.below(self.left as u64) as usize;
        self.left -= 1;
        self.cards.swap(at, self.left);
        self.cards[self.left]
    }
}

/// The rows of each tenant, the tenant with id `i + 1` at `i`. The shares of `rows` follow 1/rank
/// and add up to `rows`; which tenant has which rank is drawn from the seed.
fn tenant_rows(seed: u64, label: &str, tenants: usize, rows: u64) -> Vec<u64> {
    let zipf = Zipf::new(tenants);
    // The share of a rank ends where the running weight does, rounded down, so no row is lost.
    let end = |weight: u64| {
        (u128::from(rows) * u128::from(weight) / u128::from(zipf.total().max(1))) as u64
    };
    let mut weight = 0;
    let mut shares: Vec<u64> = (0..tenants)
        .map(|rank| {
            let before = end(weight);
            weight += zipf.weight(rank);
            end(weight) - before
        })
        .collect();
    let mut rng = DataRng::new(seed, label, 0);
    // Fisher and Yates: every order of the tenants is as likely as the others.
    for last in (1..shares.len()).rev() {
        shares.swap(last, rng.below(last as u64 + 1) as usize);
    }
    shares
}

/// A session of a chat, or a run of an agent.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Group {
    pub(crate) tenant: u64,
    /// A version 7 UUID of the time it started.
    pub(crate) id: [u8; 16],
    pub(crate) start_micros: i64,
    /// How many rows it has, at least 1.
    pub(crate) len: u64,
}

/// The sessions or runs of every tenant in key order, holding one at a time.
pub(crate) struct Groups {
    seed: u64,
    label: &'static str,
    /// The lengths, each as likely as the others.
    lengths: &'static [u64],
    /// The rows of each tenant.
    rows: Vec<u64>,
    /// Whose sessions come now.
    tenant: usize,
    /// How many of its rows are in the sessions already given.
    done: u64,
    /// The start of the last of them.
    last_ms: i64,
    rng: DataRng,
}

impl Groups {
    pub(crate) fn new(
        seed: u64,
        label: &'static str,
        tenants: usize,
        lengths: &'static [u64],
        rows: u64,
    ) -> Groups {
        Groups {
            seed,
            label,
            lengths,
            rows: tenant_rows(seed, label, tenants, rows),
            tenant: 0,
            done: 0,
            last_ms: 0,
            rng: DataRng::new(seed, label, 1),
        }
    }

    /// The next one. A tenant's last is cut to the rows it has left. No other is left with one
    /// row, so only a tenant of a single row has a group of 1 from a table whose least is 2.
    pub(crate) fn next_group(&mut self) -> Option<Group> {
        while self.done == *self.rows.get(self.tenant)? {
            self.tenant += 1;
            (self.done, self.last_ms) = (0, 0);
            self.rng = DataRng::new(self.seed, self.label, self.tenant as u64 + 1);
        }
        let all = self.rows[self.tenant];
        let left = all - self.done;
        let longest = self.lengths.iter().copied().max().unwrap_or(1);
        let mut len = (*self.rng.pick(self.lengths)).min(left);
        if left - len == 1 {
            len = if len == longest { len - 1 } else { len + 1 };
        }

        // The span is shared out by rows: a group starts somewhere in the part of the span that
        // its rows have, so the starts rise and fill the span whatever the tenant's size.
        let span_ms = u128::from((SPAN_MICROS / 1_000).unsigned_abs());
        let share = |rows: u64| (span_ms * u128::from(rows) / u128::from(all)) as u64;
        let after = share(self.done) + self.rng.below(share(len).max(1));
        let first_ms = (FIRST_START_MICROS + YEAR_2000_UNIX_MICROS) / 1_000;
        // Ids must rise: two groups never start in the same millisecond.
        let start_ms = (first_ms + after as i64).max(self.last_ms + 1);
        self.last_ms = start_ms;
        self.done += len;

        Some(Group {
            tenant: self.tenant as u64 + 1,
            id: uuid_v7(start_ms.unsigned_abs(), &mut self.rng),
            start_micros: start_ms * 1_000 - YEAR_2000_UNIX_MICROS,
            len,
        })
    }
}

/// The UUID of version 7 (RFC 9562): 48 bits of milliseconds since 1970, then random bits around
/// the version and the variant.
fn uuid_v7(unix_ms: u64, rng: &mut DataRng) -> [u8; 16] {
    let [_, _, t0, t1, t2, t3, t4, t5] = unix_ms.to_be_bytes();
    let [.., a0, a1] = rng.next_u64().to_be_bytes();
    let [b0, b1, b2, b3, b4, b5, b6, b7] = rng.next_u64().to_be_bytes();
    let (version, variant) = (0x70 | (a0 & 0x0F), 0x80 | (b0 & 0x3F));
    [
        t0, t1, t2, t3, t4, t5, version, a1, variant, b1, b2, b3, b4, b5, b6, b7,
    ]
}

/// Adds `template` with `@` as a word, `~` as a number below 10,000 and `^` as 8 hex digits.
pub(crate) fn fill(out: &mut String, template: &str, rng: &mut DataRng) {
    for c in template.chars() {
        match c {
            '@' => out.push_str(draw(rng)),
            // Writing to a `String` cannot fail.
            '~' => {
                let _ = write!(out, "{}", rng.below(10_000));
            }
            '^' => {
                let _ = write!(out, "{:08x}", rng.next_u64() >> 32);
            }
            other => out.push(other),
        }
    }
}

/// Adds `text` as a JSON string: quotes, backslashes and every control character are escaped.
pub(crate) fn push_json_string(out: &mut String, text: &str) {
    out.push('"');
    push_json_chars(out, text);
    out.push('"');
}

/// Adds `text` escaped, as part of a JSON string that is open.
pub(crate) fn push_json_chars(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
}

/// Adds a time, given in microseconds since 2000-01-01, as ISO 8601 in UTC: to the second, or to
/// the millisecond.
pub(crate) fn push_iso_time(out: &mut String, micros: i64, millis: bool) {
    let (days, in_day) = (
        micros.div_euclid(MICROS_PER_DAY),
        micros.rem_euclid(MICROS_PER_DAY),
    );
    // Howard Hinnant, "chrono-Compatible Low-Level Date Algorithms", civil_from_days, whose day 0
    // is 1970-01-01.
    let z = days + 10_957 + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let seconds = in_day / 1_000_000;
    let _ = write!(
        out,
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        seconds / 3_600,
        seconds / 60 % 60,
        seconds % 60
    );
    if millis {
        let _ = write!(out, ".{:03}", in_day / 1_000 % 1_000);
    }
    out.push('Z');
}

// ---- The distributions of the chat ----

/// Rows for one MiB of raw data, measured once: 546 bytes a row over
/// 2,112,000 rows of each of seeds 1 to 3.
const ROWS_PER_MIB: u64 = 1_920;

/// How many tenants there are. Their shares of the rows follow 1/rank.
const TENANTS: usize = 200;

/// The messages of a session, each entry as likely as the others: from 2 to 200, a median of 8
/// and a mean of about 21.
const SESSION_LENGTHS: [u64; 40] = [
    2, 2, 2, 2, 2, 3, 3, 4, 4, 4, //
    4, 5, 5, 6, 6, 6, 7, 7, 8, 8, //
    8, 9, 10, 10, 11, 12, 12, 14, 16, 18, //
    20, 22, 26, 30, 36, 44, 56, 72, 110, 200,
];

/// The share of sessions that open with a system message.
const SYSTEM_SESSIONS: (u64, u64) = (30, 100);

/// How many system prompts a tenant has. Which one opens a session follows 1/rank.
const PROMPTS: usize = 20;

/// The words of a system prompt, each count as likely as the others.
const PROMPT_WORDS: (u64, u64) = (100, 600);

/// The share of assistant messages that a tool message follows.
const TOOL_AFTER_ASSISTANT: (u64, u64) = (1, 10);

/// The words of a user message, short ones more often: the lesser of two.
const USER_WORDS: (u64, u64) = (3, 60);

/// The words of an assistant message in its paragraphs and list, short ones more often: the
/// lesser of two. A code block comes on top.
const ASSISTANT_WORDS: (u64, u64) = (40, 400);

/// The words of a sentence. The last sentence of a message also takes what would be too short.
const SENTENCE_WORDS: (u64, u64) = (6, 22);

/// The sentences of a paragraph.
const PARAGRAPH_SENTENCES: (u64, u64) = (2, 5);

/// The share of assistant messages with a fenced code block.
const CODE_BLOCKS: (u64, u64) = (15, 100);

/// The lines of a code block.
const CODE_LINES: (u64, u64) = (3, 14);

/// The share of assistant messages with a list, and the part of their words that it takes: one
/// in this many.
const LISTS: (u64, u64) = (10, 100);
const LIST_PART: u64 = 3;

/// The words of an item of a list. The last item also takes what would be too short.
const ITEM_WORDS: (u64, u64) = (3, 7);

/// The share of sentences that start with a stock phrase of the tenant.
const STOCK_SENTENCES: (u64, u64) = (1, 4);

/// How many stock phrases a tenant has. Which one a sentence starts with follows 1/rank.
const STOCK_PHRASES: usize = 300;

/// The words of a stock phrase.
const PHRASE_WORDS: (u64, u64) = (3, 6);

/// The share of user and assistant messages with words that are not ASCII, and the share of the
/// words that are not in such a message.
const NON_ASCII_MESSAGES: (u64, u64) = (3, 100);
const NON_ASCII_WORDS: (u64, u64) = (1, 4);

/// Of each 1,000 messages 2 are empty and 1 is a pasted document.
const RARE_MESSAGES: [(Rare, usize); 3] = [(Rare::No, 997), (Rare::Empty, 2), (Rare::Pasted, 1)];

/// The bytes of a pasted document, from 9 to 59 KiB, each as likely as the others. It ends with
/// the paragraph that reaches its size, so it stays under 60 KiB.
const PASTED_BYTES: [u64; 2] = [9 * 1024, 59 * 1024];

/// The words of a paragraph of a pasted document, and the share that has a heading.
const PASTED_WORDS: (u64, u64) = (30, 80);
const PASTED_HEADINGS: (u64, u64) = (1, 4);

/// The microseconds from one message of a session to the next: 1 to 120 seconds.
const GAP_MICROS: (u64, u64) = (1_000_000, 120_000_000);

/// The languages of code blocks, each as likely as the others, with the lines they are made of.
/// `@`, `~` and `^` are filled as [`fill`] says.
const LANGUAGES: [(&str, &[&str]); 4] = [
    (
        "python",
        &[
            "def @_@(@, @=None):",
            "    @ = @.@(@)",
            "    if @ is None:",
            "        raise ValueError(\"@ @ is missing\")",
            "    for @ in @.items():",
            "        @[@] = @.get(\"@\", ~)",
            "    return @",
            "",
        ],
    ),
    (
        "rust",
        &[
            "fn @_@(@: &str) -> Result<usize> {",
            "    let @ = @::@(@)?;",
            "    let mut @ = Vec::with_capacity(~);",
            "    for @ in @.iter().filter(|x| x.@ > ~) {",
            "        @.push(@.clone());",
            "    }",
            "    Ok(@.len())",
            "}",
        ],
    ),
    (
        "sql",
        &[
            "SELECT @, @, count(*) AS @",
            "FROM @_@",
            "JOIN @ ON @.id = @.@_id",
            "WHERE @ = '@' AND @ > ~",
            "GROUP BY @, @",
            "ORDER BY 3 DESC",
            "LIMIT ~;",
        ],
    ),
    (
        "bash",
        &[
            "set -euo pipefail",
            "cd /srv/app/@",
            "export @_HOME=\"$HOME/@\"",
            "./@.sh --@ ~ --@=\"@ @\"",
            "grep -rn '@' src/ | head -n ~",
            "curl -s https://@.example.com/@ | jq '.@[] | .id'",
        ],
    ),
];

/// The replies of tools in a chat, one line of JSON each, each as likely as the others.
const TOOL_REPLIES: [&str; 5] = [
    r#"{"status":"ok","id":"^","items":~}"#,
    r#"{"status":"error","code":~,"message":"@ @ @","retryable":false}"#,
    r#"{"results":[{"title":"@ @","url":"https://@.example.com/@","score":~},{"title":"@ @ @","url":"https://@.example.com/@/^","score":~}],"total":~}"#,
    r#"{"ok":true,"path":"/srv/app/@/@.txt","bytes":~,"modified":null}"#,
    r#"{"rows":[{"id":~,"name":"@","active":true},{"id":~,"name":"@","active":false}],"took_ms":~}"#,
];

/// What a message is besides an ordinary one.
#[derive(Clone, Copy)]
enum Rare {
    No,
    Empty,
    Pasted,
}

/// Who a message is from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    System,
    User,
    Assistant,
    Tool,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
        }
    }
}

// ---- The text ----

/// Whether a message has words that are not ASCII, and whether it has one yet.
#[derive(Clone, Copy)]
struct Accent {
    on: bool,
    used: bool,
}

impl Accent {
    fn new(on: bool) -> Accent {
        Accent { on, used: false }
    }

    /// Such a message has at least one of them.
    fn due(self) -> bool {
        self.on && !self.used
    }

    fn takes(&mut self, rng: &mut DataRng) -> bool {
        let takes = self.on && (!self.used || rng.chance(NON_ASCII_WORDS.0, NON_ASCII_WORDS.1));
        self.used |= takes;
        takes
    }
}

fn push_word(out: &mut String, word: &str, capital: bool) {
    let mut letters = word.chars();
    if capital && let Some(first) = letters.next() {
        out.push(first.to_ascii_uppercase());
    }
    out.push_str(letters.as_str());
}

/// How the tenants write. A tenant's stock phrases and prompts are made again each time they are
/// used, from the seed, the tenant and their number, so none is held.
struct Voice {
    seed: u64,
    phrases: Zipf,
    prompts: Zipf,
}

impl Voice {
    fn new(seed: u64) -> Voice {
        Voice {
            seed,
            phrases: Zipf::new(STOCK_PHRASES),
            prompts: Zipf::new(PROMPTS),
        }
    }

    /// The words of the stock phrase of a tenant with this number, the same every time.
    fn phrase(&self, tenant: u64, number: usize) -> Vec<&'static str> {
        let part = tenant * STOCK_PHRASES as u64 + number as u64;
        let mut rng = DataRng::new(self.seed, "chat phrase", part);
        let words = between(&mut rng, PHRASE_WORDS);
        (0..words).map(|_| draw(&mut rng)).collect()
    }

    /// Adds a sentence of `words` words, at least 1.
    fn sentence(
        &self,
        out: &mut String,
        rng: &mut DataRng,
        tenant: u64,
        words: u64,
        accent: &mut Accent,
    ) {
        let mut opened = 0;
        // A phrase could fill a message that still waits for its word that is not ASCII.
        if !accent.due() && rng.chance(STOCK_SENTENCES.0, STOCK_SENTENCES.1) {
            let phrase = self.phrase(tenant, self.phrases.sample(rng));
            if phrase.len() as u64 <= words {
                for (i, word) in phrase.iter().enumerate() {
                    if i > 0 {
                        out.push(' ');
                    }
                    push_word(out, word, i == 0);
                }
                opened = phrase.len() as u64;
            }
        }
        for i in opened..words {
            if i > 0 {
                if rng.chance(1, 8) {
                    out.push(',');
                }
                out.push(' ');
            }
            let word = if accent.takes(rng) {
                non_ascii_word(rng)
            } else {
                draw(rng)
            };
            push_word(out, word, i == 0);
        }
        out.push(match rng.below(10) {
            0 => '?',
            1 => '!',
            _ => '.',
        });
    }

    /// Adds `words` words in sentences, in paragraphs when `paragraphs`.
    fn prose(
        &self,
        out: &mut String,
        rng: &mut DataRng,
        tenant: u64,
        mut words: u64,
        paragraphs: bool,
        accent: &mut Accent,
    ) {
        let mut in_paragraph = between(rng, PARAGRAPH_SENTENCES);
        let mut first = true;
        while words > 0 {
            let mut length = between(rng, SENTENCE_WORDS).min(words);
            if words - length < SENTENCE_WORDS.0 {
                length = words;
            }
            if !first && paragraphs && in_paragraph == 0 {
                out.push_str("\n\n");
                in_paragraph = between(rng, PARAGRAPH_SENTENCES);
            } else if !first {
                out.push(' ');
            }
            self.sentence(out, rng, tenant, length, accent);
            words -= length;
            in_paragraph = in_paragraph.saturating_sub(1);
            first = false;
        }
    }

    /// The system prompt of a tenant with this number, the same every time.
    fn prompt(&self, tenant: u64, number: usize) -> String {
        let part = tenant * PROMPTS as u64 + number as u64;
        let mut rng = DataRng::new(self.seed, "chat prompt", part);
        let words = between(&mut rng, PROMPT_WORDS);
        let mut prompt = String::new();
        let mut accent = Accent::new(false);
        self.prose(&mut prompt, &mut rng, tenant, words, true, &mut accent);
        prompt
    }

    fn answer(&self, out: &mut String, rng: &mut DataRng, tenant: u64, accent: &mut Accent) {
        let words = skewed(rng, ASSISTANT_WORDS);
        let list = rng.chance(LISTS.0, LISTS.1);
        let code = rng.chance(CODE_BLOCKS.0, CODE_BLOCKS.1);
        let mut listed = if list { words / LIST_PART } else { 0 };
        self.prose(out, rng, tenant, words - listed, true, accent);
        if list {
            out.push('\n');
        }
        while listed > 0 {
            let mut length = between(rng, ITEM_WORDS).min(listed);
            if listed - length < ITEM_WORDS.0 {
                length = listed;
            }
            out.push_str("\n- ");
            self.sentence(out, rng, tenant, length, accent);
            listed -= length;
        }
        if code {
            let (language, lines) = *rng.pick(&LANGUAGES);
            out.push_str("\n\n```");
            out.push_str(language);
            out.push('\n');
            for _ in 0..between(rng, CODE_LINES) {
                let line = *rng.pick(lines);
                fill(out, line, rng);
                out.push('\n');
            }
            out.push_str("```");
        }
    }

    /// A document of at least `bytes` bytes.
    fn document(
        &self,
        out: &mut String,
        rng: &mut DataRng,
        tenant: u64,
        bytes: u64,
        accent: &mut Accent,
    ) {
        while (out.len() as u64) < bytes {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            if rng.chance(PASTED_HEADINGS.0, PASTED_HEADINGS.1) {
                fill(out, "## @ @ @\n\n", rng);
            }
            let words = between(rng, PASTED_WORDS);
            self.prose(out, rng, tenant, words, true, accent);
        }
    }
}

// ---- The rows ----

/// Where the chat stands in a session.
struct Session {
    group: Group,
    /// The number of the next message.
    seq: u64,
    /// Who the next message is from.
    role: Role,
    /// When the last message was written, or the session started.
    created: i64,
}

struct ChatRows {
    groups: Groups,
    session: Option<Session>,
    voice: Voice,
    rng: DataRng,
    rare: Deck<Rare>,
    /// Rare messages that were dealt and wait for a message that can be one.
    empty_due: u64,
    pasted_due: u64,
    pasted_sizes: Walk,
}

impl ChatRows {
    fn new(seed: u64, rows: u64) -> ChatRows {
        let mut rng = DataRng::new(seed, "chat messages", 0);
        ChatRows {
            groups: Groups::new(seed, "chat sessions", TENANTS, &SESSION_LENGTHS, rows),
            session: None,
            voice: Voice::new(seed),
            pasted_sizes: Walk::new(&mut rng),
            rng,
            rare: Deck::new(DataRng::new(seed, "chat rare", 0), &RARE_MESSAGES),
            empty_due: 0,
            pasted_due: 0,
        }
    }

    fn body(&mut self, tenant: u64, role: Role) -> String {
        match self.rare.draw() {
            Rare::No => {}
            Rare::Empty => self.empty_due += 1,
            Rare::Pasted => self.pasted_due += 1,
        }
        let (voice, rng) = (&self.voice, &mut self.rng);
        let mut body = String::new();
        match role {
            Role::System => return voice.prompt(tenant, voice.prompts.sample(rng)),
            Role::Tool => {
                let reply = *rng.pick(&TOOL_REPLIES);
                fill(&mut body, reply, rng);
                return body;
            }
            Role::User | Role::Assistant => {}
        }
        let mut accent = Accent::new(rng.chance(NON_ASCII_MESSAGES.0, NON_ASCII_MESSAGES.1));
        // People paste, so a document is a user's.
        if role == Role::User && self.pasted_due > 0 {
            self.pasted_due -= 1;
            let bytes = quantile(&PASTED_BYTES, self.pasted_sizes.step());
            voice.document(&mut body, rng, tenant, bytes, &mut accent);
        } else if self.empty_due > 0 {
            self.empty_due -= 1;
        } else if role == Role::User {
            let words = skewed(rng, USER_WORDS);
            voice.prose(&mut body, rng, tenant, words, false, &mut accent);
        } else {
            voice.answer(&mut body, rng, tenant, &mut accent);
        }
        body
    }
}

impl RowSource for ChatRows {
    fn next_row(&mut self, columns: &mut [ColumnVector]) -> Result<bool> {
        let open = self.session.take().filter(|s| s.seq < s.group.len);
        let mut session = match open {
            Some(mut session) => {
                session.created += between(&mut self.rng, GAP_MICROS) as i64;
                session
            }
            None => {
                let Some(group) = self.groups.next_group() else {
                    return Ok(false);
                };
                let system = self.rng.chance(SYSTEM_SESSIONS.0, SYSTEM_SESSIONS.1);
                Session {
                    group,
                    seq: 0,
                    role: if system { Role::System } else { Role::User },
                    // The id has the milliseconds; the microseconds under them are random.
                    created: group.start_micros + self.rng.below(1_000) as i64,
                }
            }
        };
        let (group, role) = (session.group, session.role);
        let body = self.body(group.tenant, role);
        push_values(
            columns,
            &[
                Value::I64(group.tenant as i64),
                Value::Uuid(group.id),
                Value::I32(session.seq as i32),
                Value::Text(role.name().into()),
                Value::TimestampTz(session.created),
                Value::Text(body.into()),
            ],
        )?;
        session.seq += 1;
        let (tool, of) = TOOL_AFTER_ASSISTANT;
        session.role = match role {
            Role::Assistant if self.rng.chance(tool, of) => Role::Tool,
            Role::User => Role::Assistant,
            Role::System | Role::Tool | Role::Assistant => Role::User,
        };
        self.session = Some(session);
        Ok(true)
    }
}

/// Chat messages of many tenants.
pub struct Chat;

impl Dataset for Chat {
    fn name(&self) -> &str {
        "chat"
    }

    fn kind(&self) -> Kind {
        Kind::Text
    }

    fn is_real(&self) -> bool {
        false
    }

    /// Tenant, session, sequence, role, when it was created and the body; the first three are the
    /// key.
    fn schema(&self) -> Arc<TableSchema> {
        use ColumnType as T;
        let columns = [T::I64, T::Uuid, T::I32, T::Text, T::TimestampTz, T::Text];
        schema_of(1, &columns.map(|ty| (ty, false)))
    }

    fn clock(&self, scale: Scale) -> Option<WriteClock> {
        let rows = scale.0.saturating_mul(ROWS_PER_MIB);
        Some(clock_on(ColumnId(5), rows))
    }

    fn rows(&self, seed: u64, scale: Scale) -> Result<RowIter<'_>> {
        let rows = rows_of(scale, ROWS_PER_MIB)?;
        let source = ChatRows::new(seed, rows);
        Ok(Box::new(Batches::new(self.schema(), source)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_0_gives_no_rows_and_no_error() {
        let mut rows = Chat.rows(1, Scale(0)).unwrap();
        assert!(rows.next().is_none());
        assert!(Chat.clock(Scale(0)).unwrap().tick_micros >= 1);
    }

    #[test]
    fn a_scale_of_more_rows_than_we_count_is_refused() {
        let result = Chat.rows(1, Scale(u64::MAX));
        assert!(matches!(result, Err(Error::InvalidArgument(_))));
        assert!(Chat.clock(Scale(u64::MAX)).unwrap().tick_micros >= 1);
    }

    #[test]
    fn the_schema_is_valid() {
        Chat.schema().validate().unwrap();
    }

    #[test]
    fn the_shares_add_up_and_the_seed_places_them() {
        for rows in [0, 1, 5, 199, 200, 1_800, 14_400, 1 << 40] {
            let shares = tenant_rows(7, "test", TENANTS, rows);
            assert_eq!(shares.len(), TENANTS);
            assert_eq!(shares.iter().sum::<u64>(), rows);
        }
        let mut sorted = tenant_rows(7, "test", 4, 25);
        sorted.sort_unstable_by(|a, b| b.cmp(a));
        // 1, 1/2, 1/3 and 1/4 of 25 are 12, 6, 4 and 3.
        assert_eq!(sorted, [12, 6, 4, 3]);
        let first: Vec<_> = (0..50)
            .map(|seed| {
                let shares = tenant_rows(seed, "test", 4, 25);
                shares.iter().position(|&s| s == 12).unwrap()
            })
            .collect();
        assert!((0..4).all(|tenant| first.contains(&tenant)), "{first:?}");
    }

    #[test]
    fn groups_are_cut_to_the_rows_and_none_is_left_with_one() {
        for rows in [0, 1, 2, 3, 201, 1_000, 5_000] {
            let mut groups = Groups::new(3, "test", 1, &SESSION_LENGTHS, rows);
            let (mut seen, mut last) = (0, None);
            while let Some(group) = groups.next_group() {
                assert!(
                    group.len <= 200 && (group.len >= 2 || rows == 1),
                    "{group:?}"
                );
                assert!(last < Some(group.id), "{group:?}");
                (seen, last) = (seen + group.len, Some(group.id));
            }
            assert_eq!(seen, rows);
        }
    }

    #[test]
    fn a_uuid_holds_its_milliseconds_version_and_variant() {
        let mut rng = DataRng::new(1, "uuid", 0);
        for _ in 0..100 {
            let id = uuid_v7(0x0123_4567_89AB, &mut rng);
            assert_eq!(id[..6], [0x01, 0x23, 0x45, 0x67, 0x89, 0xAB]);
            assert_eq!(id[6] >> 4, 7);
            assert_eq!(id[8] >> 6, 0b10);
        }
    }

    #[test]
    fn json_strings_escape_quotes_backslashes_and_controls() {
        let mut out = String::new();
        push_json_string(&mut out, "a\"b\\c\n\r\t\u{0}\u{1b}\u{7f}é");
        let want = concat!(r#""a\"b\\c\n\r\t\u0000\u001b\u007f"#, "é\"");
        assert_eq!(out, want);
    }

    #[test]
    fn times_are_written_as_iso_8601() {
        let of = |micros, millis| {
            let mut out = String::new();
            push_iso_time(&mut out, micros, millis);
            out
        };
        assert_eq!(of(0, false), "2000-01-01T00:00:00Z");
        assert_eq!(of(-1, true), "1999-12-31T23:59:59.999Z");
        assert_eq!(of(FIRST_START_MICROS, false), "2026-01-01T00:00:00Z");
        let last = FIRST_START_MICROS + SPAN_MICROS - 1;
        assert_eq!(of(last, true), "2026-06-29T23:59:59.999Z");
    }

    #[test]
    fn a_deck_deals_every_card_once_a_round() {
        let mut deck = Deck::new(DataRng::new(1, "deck", 0), &[('a', 7), ('b', 1)]);
        for _ in 0..50 {
            let round: String = (0..8).map(|_| deck.draw()).collect();
            assert_eq!(round.matches('b').count(), 1, "{round}");
        }
    }

    #[test]
    fn a_quarter_of_the_sentences_start_with_a_stock_phrase_of_the_tenant() {
        let voice = Voice::new(1);
        let stock: Vec<String> = (0..STOCK_PHRASES)
            .map(|number| {
                let mut phrase = String::new();
                for (i, word) in voice.phrase(7, number).iter().enumerate() {
                    phrase.push_str(if i == 0 { "" } else { " " });
                    push_word(&mut phrase, word, i == 0);
                }
                phrase
            })
            .collect();
        let mut rng = DataRng::new(1, "stock", 0);
        let (mut with, mut first) = (0, 0);
        for _ in 0..10_000 {
            let mut sentence = String::new();
            voice.sentence(&mut sentence, &mut rng, 7, 10, &mut Accent::new(false));
            with += u64::from(stock.iter().any(|phrase| sentence.starts_with(phrase)));
            first += u64::from(sentence.starts_with(&stock[0]));
        }
        assert!((2_300..=2_700).contains(&with), "{with} of 10,000");
        // The first phrase has 1 in H(300), about 6.3, of them.
        assert!((300..=500).contains(&first), "{first} of 10,000");
    }

    #[test]
    fn a_system_message_is_one_of_its_tenants_20_prompts_unchanged() {
        let voice = Voice::new(1);
        let mut seen = 0;
        for batch in Chat.rows(1, Scale(1)).unwrap() {
            let batch = batch.unwrap();
            for row in 0..batch.rows {
                let value = |column: usize| batch.columns[column].get(row).unwrap();
                if value(3) != Value::Text("system".into()) {
                    continue;
                }
                let (Value::I64(tenant), Value::Text(body)) = (value(0), value(5)) else {
                    panic!("a row of other types");
                };
                let tenant = tenant.unsigned_abs();
                let own = (0..PROMPTS).any(|number| voice.prompt(tenant, number) == *body);
                assert!(own, "row {row} of tenant {tenant}");
                seen += 1;
            }
        }
        assert!(seen > 0);
    }

    #[test]
    fn a_quantile_joins_its_points() {
        let points = [10, 20, 100];
        assert_eq!(quantile(&points, 0), 10);
        assert_eq!(quantile(&points, 1 << 30), 15);
        assert_eq!(quantile(&points, 1 << 31), 20);
        assert_eq!(quantile(&points, 3 << 30), 60);
        assert_eq!(quantile(&points, u32::MAX), 99);
    }
}
