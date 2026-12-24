//! Properties of the Chat dataset.

use base::keyenc::encode_key;
use base::{BATCH_ROWS, Batch, ColumnData, Value};
use datagen::chat::Chat;
use datagen::fingerprint::Fingerprint;
use datagen::{Dataset, Scale, raw_bytes};
use std::collections::{BTreeMap, BTreeSet};
use testkit::for_each_seed;

/// Seeds of the tests at `Scale(1)`, and of those at `Scale(8)`, which take longer each and run
/// no more however many are asked for.
const SEEDS: u64 = 25;
const LARGE_SEEDS: u64 = 3;

const MIB: u64 = 1 << 20;
/// 2026-01-01T00:00:00Z and 180 days, in microseconds since 2000-01-01.
const FIRST_START: i64 = 820_540_800_000_000;
const SPAN: i64 = 180 * 86_400_000_000;

/// Runs `check` on the first [`LARGE_SEEDS`] of the seeds the run was asked for: each makes 8 MiB,
/// which in a debug build is too much for all 25 seeds of `cargo xtask check`.
fn for_large_seeds(check: impl Fn(u64)) {
    let first = testkit::seeds(LARGE_SEEDS)[0];
    for_each_seed(LARGE_SEEDS, |seed| {
        if seed - first < LARGE_SEEDS {
            check(seed);
        }
    });
}

fn batches(seed: u64, scale: u64) -> Vec<Batch> {
    let rows = Chat.rows(seed, Scale(scale)).unwrap();
    rows.map(Result::unwrap).collect()
}

fn fingerprint(batches: &[Batch]) -> u64 {
    let mut fingerprint = Fingerprint::new();
    for batch in batches {
        fingerprint.add_batch(batch).unwrap();
    }
    fingerprint.finish()
}

struct Message {
    tenant: i64,
    session: [u8; 16],
    seq: i32,
    role: String,
    created: i64,
    body: String,
}

fn messages(seed: u64, scale: u64) -> Vec<Message> {
    let mut messages = Vec::new();
    for batch in batches(seed, scale) {
        for row in 0..batch.rows {
            let value = |column: usize| batch.columns[column].get(row).unwrap();
            let values = [0, 1, 2, 3, 4, 5].map(value);
            let [
                Value::I64(tenant),
                Value::Uuid(session),
                Value::I32(seq),
                Value::Text(role),
                Value::TimestampTz(created),
                Value::Text(body),
            ] = values
            else {
                panic!("a row of other types: {values:?}");
            };
            messages.push(Message {
                tenant,
                session,
                seq,
                role: role.into(),
                created,
                body: body.into(),
            });
        }
    }
    messages
}

/// The messages of each session, in order.
fn sessions(messages: &[Message]) -> Vec<&[Message]> {
    messages
        .chunk_by(|a, b| (a.tenant, a.session) == (b.tenant, b.session))
        .collect()
}

/// `part` of `whole` is from `least` to `most` in 1,000.
#[track_caller]
fn assert_share(what: &str, part: usize, whole: usize, least: usize, most: usize) {
    assert!(
        part * 1_000 >= whole * least && part * 1_000 <= whole * most,
        "{what}: {part} of {whole}, not from {least} to {most} in 1,000"
    );
}

/// CI runs this on three platforms: the rows are the same on each.
#[test]
fn the_rows_of_seeds_1_2_and_3_never_change() {
    let found = [1, 2, 3].map(|seed| format!("{:016x}", fingerprint(&batches(seed, 1))));
    // Recorded from this code. A change here changes every result measured on this dataset.
    let recorded = ["d7b23717aa2c4f0a", "da83b04dc7e8ecb5", "66cad835bb3c1da5"];
    assert_eq!(found, recorded);
}

#[test]
fn a_seed_gives_the_same_batches_again_and_another_seed_others() {
    for_each_seed(SEEDS, |seed| {
        let first = batches(seed, 1);
        assert!(first == batches(seed, 1), "two runs of one seed differ");
        assert_ne!(fingerprint(&first), fingerprint(&batches(seed + 1, 1)));
    });
}

#[test]
fn keys_rise_and_every_batch_but_the_last_is_full() {
    let schema = Chat.schema();
    for_each_seed(SEEDS, |seed| {
        let batches = batches(seed, 1);
        let (last, full) = batches.split_last().unwrap();
        assert!(full.iter().all(|batch| batch.rows == BATCH_ROWS));
        assert!((1..=BATCH_ROWS).contains(&last.rows));
        let (mut before, mut key) = (Vec::new(), Vec::new());
        for batch in &batches {
            assert_eq!(batch.selection, None);
            for (def, column) in schema.columns.iter().zip(&batch.columns) {
                assert_eq!(column.len(), batch.rows);
                assert_eq!(column.validity, None, "column {} has a null", def.id.0);
            }
            for row in 0..batch.rows {
                let values: Vec<_> = (0..3)
                    .map(|column| batch.columns[column].get(row).unwrap())
                    .collect();
                key.clear();
                encode_key(&values, &[], &mut key).unwrap();
                assert!(before < key, "row {row} does not rise: {values:?}");
                std::mem::swap(&mut before, &mut key);
            }
        }
    });
}

#[test]
fn the_raw_size_is_within_20_percent_of_the_scale() {
    let check = |seed, scale| {
        let bytes: u64 = batches(seed, scale).iter().map(raw_bytes).sum();
        assert!(
            (scale * MIB * 4 / 5..=scale * MIB * 6 / 5).contains(&bytes),
            "{bytes} raw bytes at scale {scale}"
        );
    };
    for_each_seed(SEEDS, |seed| check(seed, 1));
    for_large_seeds(|seed| check(seed, 8));
}

#[test]
fn at_scale_8_tenants_sizes_and_text_are_as_asked() {
    for_large_seeds(|seed| {
        let batches = batches(seed, 8);
        let mut not_ascii = false;
        for batch in &batches {
            let ColumnData::Text(bodies) = &batch.columns[5].data else {
                panic!("the body is not text");
            };
            for row in 0..batch.rows {
                let body = std::str::from_utf8(bodies.get(row).unwrap()).unwrap();
                not_ascii |= !body.is_ascii();
            }
        }
        assert!(not_ascii, "every body is ASCII");

        let messages = messages(seed, 8);
        let mut tenants = BTreeMap::new();
        for message in &messages {
            assert!((1..=200).contains(&message.tenant), "{}", message.tenant);
            *tenants.entry(message.tenant).or_insert(0) += 1;
        }
        let largest = tenants.values().copied().max().unwrap();
        assert_share("the largest tenant", largest, messages.len(), 100, 250);
        assert!(messages.iter().any(|m| m.body.len() > 8 * 1024));
        assert!(messages.iter().any(|m| m.body.is_empty()));
        for session in sessions(&messages) {
            for (i, message) in session.iter().enumerate() {
                assert_eq!(message.seq, i as i32, "a gap in a session");
            }
        }
    });
}

#[test]
fn sessions_start_in_180_days_under_version_7_ids_and_their_messages_follow() {
    for_large_seeds(|seed| {
        let messages = messages(seed, 8);
        let sessions = sessions(&messages);
        let mut lengths = Vec::new();
        for session in &sessions {
            let first = &session[0];
            assert!(
                (2..=200).contains(&session.len()),
                "{} messages",
                session.len()
            );
            lengths.push(session.len());
            assert!(
                (FIRST_START..FIRST_START + SPAN).contains(&first.created),
                "starts at {}",
                first.created
            );
            // 2000-01-01 is 946,684,800,000 ms after 1970.
            let ms = first.created / 1_000 + 946_684_800_000;
            let id = first.session;
            assert_eq!(id[..6], ms.to_be_bytes()[2..], "the id has another time");
            assert_eq!((id[6] >> 4, id[8] >> 6), (7, 0b10), "{id:?}");
            for pair in session.windows(2) {
                let gap = pair[1].created - pair[0].created;
                assert!(
                    (1_000_000..=120_000_000).contains(&gap),
                    "a gap of {gap} us"
                );
            }
        }
        lengths.sort_unstable();
        let median = lengths[lengths.len() / 2];
        assert!((6..=10).contains(&median), "a median of {median} messages");
        // Both ends of the 180 days have sessions.
        let starts = || sessions.iter().map(|session| session[0].created);
        assert!(starts().min().unwrap() < FIRST_START + SPAN / 20);
        assert!(starts().max().unwrap() > FIRST_START + SPAN - SPAN / 20);
    });
}

#[test]
fn a_session_opens_with_a_prompt_or_a_user_and_then_takes_turns() {
    for_large_seeds(|seed| {
        let messages = messages(seed, 8);
        let sessions = sessions(&messages);
        let (mut with_system, mut assistants, mut tools) = (0, 0, 0);
        let mut prompts: BTreeMap<i64, BTreeSet<&str>> = BTreeMap::new();
        let mut system_messages = 0;
        for session in &sessions {
            let system = session[0].role == "system";
            with_system += usize::from(system);
            let mut want = if system { "system" } else { "user" };
            for message in *session {
                let after_assistant = want == "user" && message.role == "tool";
                assert!(
                    message.role == want || after_assistant,
                    "{} where {want} was due",
                    message.role
                );
                want = match message.role.as_str() {
                    "user" => "assistant",
                    _ => "user",
                };
                match message.role.as_str() {
                    "system" => {
                        system_messages += 1;
                        let words = message.body.split_whitespace().count();
                        assert!((100..=600).contains(&words), "a prompt of {words} words");
                        let own = prompts.entry(message.tenant).or_default();
                        own.insert(&message.body);
                    }
                    "assistant" => assistants += 1,
                    "tool" => tools += 1,
                    _ => {}
                }
            }
        }
        assert_share(
            "sessions with a prompt",
            with_system,
            sessions.len(),
            250,
            350,
        );
        assert_share("tool messages per answer", tools, assistants, 80, 120);
        assert!(prompts.values().all(|own| own.len() <= 20));
        // The same prompts open session after session.
        let distinct: usize = prompts.values().map(BTreeSet::len).sum();
        assert!(distinct < system_messages, "no prompt comes twice");
    });
}

#[test]
fn words_lists_code_and_rare_messages_come_as_often_as_written() {
    for_large_seeds(|seed| {
        let messages = messages(seed, 8);
        let written: Vec<_> = messages
            .iter()
            .filter(|m| m.role == "user" || m.role == "assistant")
            .collect();
        let (mut answers, mut code, mut lists, mut not_ascii) = (0, 0, 0, 0);
        let (mut empty, mut pasted) = (0, 0);
        for message in &written {
            let body = message.body.as_str();
            not_ascii += usize::from(!body.is_ascii());
            if body.is_empty() {
                empty += 1;
            } else if body.len() >= 9 * 1024 {
                assert_eq!(message.role, "user", "only a user pastes");
                assert!(body.len() <= 60 * 1024, "{} bytes pasted", body.len());
                pasted += 1;
            } else if message.role == "user" {
                let words = body.split_whitespace().count();
                assert!((3..=60).contains(&words), "a user wrote {words} words");
            } else {
                answers += 1;
                let prose = body.split("\n\n```").next().unwrap();
                let words = prose.split_whitespace().filter(|&w| w != "-").count();
                assert!((40..=400).contains(&words), "an answer of {words} words");
                let fences = body.matches("```").count();
                assert!(fences == 0 || fences == 2, "{fences} fences");
                code += usize::from(fences == 2);
                lists += usize::from(body.contains("\n- "));
            }
        }
        assert_share("answers with code", code, answers, 125, 175);
        assert_share("answers with a list", lists, answers, 80, 120);
        assert_share("not ASCII", not_ascii, written.len(), 22, 38);
        // 2 and 1 of each 1,000 messages of any role are dealt; one may still wait at the end.
        let dealt = messages.len() / 1_000;
        assert!(
            (2 * dealt - 1..=2 * dealt + 2).contains(&empty),
            "{empty} empty"
        );
        assert!((dealt - 1..=dealt + 1).contains(&pasted), "{pasted} pasted");
    });
}

#[test]
fn a_tool_message_is_one_line_of_json() {
    for_each_seed(SEEDS, |seed| {
        let messages = messages(seed, 1);
        let replies: Vec<_> = messages.iter().filter(|m| m.role == "tool").collect();
        assert!(!replies.is_empty());
        for reply in replies {
            assert!(!reply.body.contains('\n'), "{}", reply.body);
            let value: serde_json::Value = serde_json::from_str(&reply.body).unwrap();
            assert!(value.is_object(), "{}", reply.body);
        }
    });
}

#[test]
fn about_10_rows_are_written_in_a_tick_of_the_clock() {
    let schema = Chat.schema();
    for scale in [1, 8] {
        let clock = Chat.clock(Scale(scale)).unwrap();
        let column = schema.columns.iter().find(|c| c.id == clock.column);
        assert_eq!(column.unwrap().ty, base::ColumnType::TimestampTz);
        assert_eq!(clock.start_micros, FIRST_START);
        let rows: usize = batches(1, scale).iter().map(|batch| batch.rows).sum();
        let per_tick = rows as i64 / (SPAN / clock.tick_micros);
        assert!((9..=11).contains(&per_tick), "{per_tick} rows in a tick");
    }
}
