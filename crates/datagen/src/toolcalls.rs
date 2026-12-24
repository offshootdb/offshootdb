//! The Tool calls dataset (M04-S2): the calls that agents make to their tools.
//!
//! **This data is made up.** No call, result or log line in it comes from a real system.
//!
//! It imitates what in real agent logs matters for compression: a few tenants and tools that make
//! most of the calls, arguments and results whose keys repeat, arrays of objects of one shape,
//! paths, URLs and ids that come back, ids, steps and times that rise, errors from a small set of
//! templates, and now and then a very long log of near identical lines.
//!
//! It leaves out what ties one call to the next: a run does not read the file that its search
//! found, no result repeats its arguments, and no call is retried. A call that failed or timed out
//! has a result like any other. The
//! words are syllables drawn by Zipf's law and no code or log means anything. Results hold no
//! fraction, no binary data and no document that is not a log.
//!
//! So a result on this data must always be shown beside a result on a real dataset.

use crate::chat::{
    Batches, Deck, Group, Groups, RowSource, Walk, between, clock_on, fill, push_iso_time,
    push_json_chars, push_json_string, push_values, quantile, rows_of, schema_of,
};
use crate::rng::DataRng;
use crate::words::{Zipf, draw, sentence};
use crate::{Dataset, Kind, RowIter, Scale, WriteClock};
use base::{ColumnId, ColumnType, ColumnVector, Result, TableSchema, Value};
use std::fmt::Write as _;
use std::sync::Arc;

// ---- The distributions ----

/// Rows for one MiB of raw data. It is a whole number of rounds of [`RESULT_SIZES`], so a scale
/// of `n` holds `4n` logs, not one more or fewer by chance, and the sizes of the medium results
/// and the logs were chosen to fit it: measured once: 2,624 bytes a row over 400,000 rows of each
/// of seeds 1 to 3.
const ROWS_PER_MIB: u64 = 400;

/// How many tenants there are. Their shares of the rows follow 1/rank.
const TENANTS: usize = 50;

/// The steps of a run, each entry as likely as the others: from 1 to 80, a median of 8.
const RUN_LENGTHS: [u64; 40] = [
    1, 1, 1, 2, 2, 2, 3, 3, 3, 4, //
    4, 4, 5, 5, 5, 6, 6, 7, 7, 8, //
    8, 9, 10, 10, 11, 12, 13, 14, 16, 18, //
    20, 22, 25, 28, 32, 36, 42, 50, 62, 80,
];

/// The share of calls that are ok, and of those that are an error; the rest time out.
const OK_IN_100: u64 = 92;
const ERROR_IN_100: u64 = 6;

/// The size of a result: of each 100 calls 90 give under 2 KiB, 9 from 2 to 32 KiB and 1 a log
/// from 32 to 200 KiB.
const RESULT_SIZES: [(Size, usize); 3] = [(Size::Small, 90), (Size::Medium, 9), (Size::Large, 1)];

/// The quantiles of the bytes a small result's array is filled to. One entry past that and the
/// keys after the array keep it under 2 KiB.
const SMALL_BYTES: [u64; 9] = [100, 200, 300, 400, 500, 650, 800, 1_100, 1_500];

/// The quantiles of the bytes of a medium result, more of them small.
const MEDIUM_BYTES: [u64; 9] = [
    2_048, 3_000, 4_300, 6_000, 8_000, 10_800, 15_000, 21_500, 31_000,
];

/// The quantiles of the bytes of a log, more of them small.
const LOG_BYTES: [u64; 9] = [
    32 * 1024,
    40 * 1024,
    50 * 1024,
    62 * 1024,
    78 * 1024,
    96 * 1024,
    118 * 1024,
    150 * 1024,
    199 * 1024,
];

/// The quantiles of the milliseconds a call takes, when it does not time out.
const DURATION_MS: [u64; 9] = [1, 8, 25, 60, 140, 350, 900, 3_000, 45_000];

/// A call that times out took one of these limits, and up to 50 ms more.
const TIMEOUT_MS: [u64; 3] = [30_000, 60_000, 120_000];
const TIMEOUT_OVER_MS: u64 = 50;

/// The microseconds from the end of a call to the start of the next: 0.1 to 5 seconds.
const THINK_MICROS: (u64, u64) = (100_000, 5_000_000);

/// The share of values that may be missing that are null.
const NULLS: (u64, u64) = (3, 10);

/// The entries of an array that is not the one that fills the result.
const FEW: (u64, u64) = (1, 3);

/// How many paths, URLs, hosts and ids of each prefix a tenant has. Which one a value is follows
/// 1/rank, so the same come back.
const PATHS: usize = 200;
const HOSTS: usize = 20;
const IDS: usize = 500;

/// A time in a result is up to this long before the call: 90 days.
const PAST_MICROS: u64 = 90 * 86_400_000_000;

const EXTENSIONS: [&str; 8] = ["rs", "py", "ts", "go", "json", "toml", "md", "log"];

/// The levels of log lines, each entry as likely as the others: 65% INFO, 20% DEBUG, 10% WARN and
/// 5% ERROR.
const LOG_LEVELS: [&str; 20] = [
    "INFO", "INFO", "INFO", "INFO", "INFO", "INFO", "INFO", "INFO", "INFO", "INFO", "INFO", "INFO",
    "INFO", "DEBUG", "DEBUG", "DEBUG", "DEBUG", "WARN", "WARN", "ERROR",
];

/// The lines of one log come from this many paths.
const LOG_PATHS: usize = 8;

/// The microseconds from one log line to the next: up to 2 seconds.
const LOG_GAP_MICROS: (u64, u64) = (0, 2_000_000);

/// The messages of log lines, filled as [`fill`] says, each as likely as the others.
const LOG_MESSAGES: [&str; 20] = [
    "request § finished in ~ ms",
    "request § started method=GET route=/@/@",
    "retrying connection to @.example.com, attempt ~",
    "cache miss for key \"@:~\"",
    "cache hit for key \"@:~\"",
    "wrote ~ bytes to /var/lib/@/@.dat",
    "user usr_§ signed in from region @",
    "slow query took ~ ms: SELECT * FROM @ WHERE id = ~",
    "failed to parse \"C:\\@\\@.cfg\"\tskipping",
    "worker ~ picked up job § from queue @",
    "job § completed status=ok items=~",
    "health check passed for @",
    "rate limit at ~ of ~ for client @",
    "compiled @ @ in ~ ms",
    "\u{1b}[33mwarning\u{1b}[0m: unused variable `@`",
    "connection pool size=~ idle=~ waiting=~",
    "flushed ~ records, offset ~",
    "heartbeat from node @-~ lag=~ ms",
    "config key @.@ changed by @",
    "@ @ @ @",
];

/// The messages of errors.
const ERRORS: [&str; 30] = [
    "file not found: /srv/@/@.rs",
    "permission denied: /var/lib/@/@",
    "is a directory: /srv/@/@",
    "no space left on device while writing /tmp/@",
    "connection refused by @.example.com:~",
    "connection reset by peer",
    "could not resolve host @.example.com",
    "TLS handshake with @.example.com failed",
    "HTTP 500 from https://api.example.com/@",
    "HTTP 503 from https://api.example.com/@",
    "HTTP 404: no such resource `@`",
    "HTTP 401: the token has expired",
    "HTTP 429: rate limit exceeded, retry in ~ s",
    "invalid argument `@`: expected a number, got \"@\"",
    "missing required argument `@`",
    "unknown field `@` at line ~",
    "syntax error at or near \"@\" at character ~",
    "relation \"@\" does not exist",
    "column \"@\" does not exist",
    "duplicate key value violates unique constraint \"@_pkey\"",
    "command exited with status ~",
    "command not found: @",
    "process killed by signal 9",
    "out of memory after allocating ~ MB",
    "merge conflict in /srv/@/@.ts",
    "patch does not apply at line ~",
    "test @_@ failed: left != right",
    "quota exceeded for project @",
    "record § is locked by another writer",
    "unexpected end of JSON input at position ~",
];

/// The messages of timeouts.
const TIMEOUTS: [&str; 10] = [
    "timed out after ~ ms",
    "deadline exceeded while waiting for @.example.com",
    "read timeout on https://api.example.com/@",
    "connect timeout to @.example.com:~",
    "lock wait timeout on table @",
    "query cancelled after ~ ms",
    "command still running after ~ s, killed",
    "the page did not load within ~ ms",
    "no heartbeat from worker ~ for ~ s",
    "gateway timeout from @",
];

const LINES_OF_CODE: &[&str] = &[
    "use std::@::@;",
    "import { @, @ } from \"./@\";",
    "def @_@(@):",
    "    return @.@(@)",
    "    let @ = @::new(~);",
    "    if @.len() > ~ {",
    "        println!(\"@: {}\", @);",
    "    }",
    "const @ = /^@\\d+\\s*$/;",
    "\t@ := @.@(ctx, \"@\")",
    "# @ @ @ @",
    "",
];

const COMMANDS: &[&str] = &[
    "cargo test -p @ -- --nocapture",
    "git commit -m \"@ @ @\"",
    "rg -n '@_\\w+' src/@",
    "npm run @ -- --@=~",
    "python3 -m @.@ --limit ~",
    "docker compose logs --tail=~ @",
    "ls -la /srv/@ | grep \"@\"",
    "curl -sS -X POST https://api.example.com/@ -d '{\"@\": ~}'",
];

const QUERIES: &[&str] = &[
    "SELECT id, name, created FROM @ WHERE @ = '@' ORDER BY created DESC LIMIT ~",
    "SELECT count(*) FROM @_@ WHERE created > now() - interval '~ days'",
    "SELECT @, sum(total_cents) FROM @ GROUP BY @ HAVING count(*) > ~",
    "UPDATE @ SET @ = '@', updated = now() WHERE id = ~",
];

// ---- The tools ----

/// What a value of an argument or of a result looks like.
#[derive(Debug)]
enum Shape {
    /// A word.
    Word,
    /// A sentence of 2 words to this many.
    Text(u64),
    /// A whole number below this.
    Int(u64),
    /// The number of the entry in the array that fills the result, from 1.
    Nth,
    Bool,
    /// A time up to [`PAST_MICROS`] before the call.
    Time,
    /// A path, URL or host of the tenant.
    Path,
    Url,
    Host,
    Email,
    /// The id of something the tenant has, with this prefix.
    Id(&'static str),
    /// 8 new hex digits.
    Hex,
    /// A string from one of these templates.
    Line(&'static [&'static str]),
    /// One of these strings.
    OneOf(&'static [&'static str]),
    /// One of these numbers, as written.
    Number(&'static [&'static str]),
    /// null, or the value.
    Maybe(&'static Shape),
    Object(&'static [(&'static str, Shape)]),
    /// An array of [`FEW`] entries.
    Few(&'static Shape),
    /// The array that fills the result to its size, with at least 1 entry. A result has one.
    Rows(&'static Shape),
}

struct Tool {
    name: &'static str,
    /// The keys of the arguments, in order.
    args: &'static [(&'static str, Shape)],
    /// The keys of the result, in order.
    result: &'static [(&'static str, Shape)],
}

use Shape as S;

const CODE: Shape = S::Line(LINES_OF_CODE);
const STATES: Shape = S::OneOf(&["open", "in_progress", "blocked", "done"]);
const PRIORITIES: Shape = S::OneOf(&["low", "normal", "high", "urgent"]);
const REGIONS: Shape = S::OneOf(&["eu-1", "us-1", "us-2", "ap-1"]);
const LEVELS: Shape = S::OneOf(&["debug", "info", "warn", "error"]);
const LANGUAGES: Shape = S::OneOf(&["en", "de", "fr", "es", "ja", "hi"]);
const HTTP_STATUS: Shape = S::Number(&["200", "200", "200", "201", "204", "404", "500"]);

/// The tools, the most called first: the r-th is called about 1/r as often as the first.
const TOOLS: [Tool; 30] = [
    Tool {
        name: "search",
        args: &[
            ("query", S::Text(8)),
            ("limit", S::Int(50)),
            (
                "filters",
                S::Object(&[("site", S::Host), ("since", S::Time)]),
            ),
        ],
        result: &[
            ("total", S::Int(10_000)),
            ("took_ms", S::Int(900)),
            (
                "results",
                S::Rows(&S::Object(&[
                    ("title", S::Text(7)),
                    ("url", S::Url),
                    ("score", S::Int(100)),
                    ("snippet", S::Text(12)),
                    ("published", S::Maybe(&S::Time)),
                ])),
            ),
        ],
    },
    Tool {
        name: "read_file",
        args: &[
            ("path", S::Path),
            ("start_line", S::Int(500)),
            ("max_lines", S::Int(400)),
        ],
        result: &[
            ("path", S::Path),
            ("size", S::Int(90_000)),
            ("encoding", S::OneOf(&["utf-8"])),
            (
                "lines",
                S::Rows(&S::Object(&[("number", S::Nth), ("text", CODE)])),
            ),
            ("truncated", S::Bool),
        ],
    },
    Tool {
        name: "run_command",
        args: &[
            ("command", S::Line(COMMANDS)),
            ("cwd", S::Path),
            ("timeout_s", S::Int(600)),
            ("env", S::Object(&[("CI", S::Bool), ("LOG_LEVEL", LEVELS)])),
        ],
        result: &[
            ("exit_code", S::Number(&["0", "0", "0", "1", "2", "101"])),
            ("signal", S::Maybe(&S::OneOf(&["SIGTERM", "SIGKILL"]))),
            ("cwd", S::Path),
            (
                "output",
                S::Rows(&S::Object(&[
                    ("stream", S::OneOf(&["stdout", "stderr"])),
                    ("text", CODE),
                ])),
            ),
        ],
    },
    Tool {
        name: "http_request",
        args: &[
            ("method", S::OneOf(&["GET", "GET", "POST", "PUT", "DELETE"])),
            ("url", S::Url),
            (
                "headers",
                S::Object(&[
                    ("accept", S::OneOf(&["application/json", "text/plain"])),
                    ("x-request-id", S::Hex),
                ]),
            ),
            (
                "body",
                S::Maybe(&S::Object(&[("name", S::Word), ("dry_run", S::Bool)])),
            ),
        ],
        result: &[
            ("status", HTTP_STATUS),
            (
                "headers",
                S::Object(&[
                    ("content-type", S::OneOf(&["application/json"])),
                    ("date", S::Time),
                    ("x-cache", S::OneOf(&["HIT", "MISS"])),
                ]),
            ),
            (
                "body",
                S::Object(&[
                    (
                        "items",
                        S::Rows(&S::Object(&[
                            ("id", S::Id("itm")),
                            ("name", S::Word),
                            ("active", S::Bool),
                            ("tag", S::Maybe(&S::Word)),
                        ])),
                    ),
                    ("next", S::Maybe(&S::Hex)),
                ]),
            ),
        ],
    },
    Tool {
        name: "query_database",
        args: &[
            ("database", S::OneOf(&["primary", "replica", "analytics"])),
            ("sql", S::Line(QUERIES)),
            ("max_rows", S::Int(1_000)),
        ],
        result: &[
            (
                "columns",
                S::Few(&S::OneOf(&["id", "name", "created", "total_cents"])),
            ),
            (
                "rows",
                S::Rows(&S::Object(&[
                    ("id", S::Int(1_000_000)),
                    ("name", S::Word),
                    ("created", S::Time),
                    ("total_cents", S::Int(500_000)),
                    ("active", S::Bool),
                    ("note", S::Maybe(&S::Text(6))),
                ])),
            ),
            ("row_count", S::Int(1_000)),
        ],
    },
    Tool {
        name: "write_file",
        args: &[("path", S::Path), ("content", CODE), ("create", S::Bool)],
        result: &[
            ("path", S::Path),
            ("bytes_written", S::Int(90_000)),
            (
                "changes",
                S::Rows(&S::Object(&[
                    ("line", S::Int(2_000)),
                    ("before", S::Maybe(&CODE)),
                    ("after", CODE),
                ])),
            ),
        ],
    },
    Tool {
        name: "list_directory",
        args: &[
            ("path", S::Path),
            ("recursive", S::Bool),
            ("max_entries", S::Int(1_000)),
        ],
        result: &[
            ("path", S::Path),
            (
                "entries",
                S::Rows(&S::Object(&[
                    ("name", S::Word),
                    ("kind", S::OneOf(&["file", "file", "file", "dir", "link"])),
                    ("size", S::Int(1_000_000)),
                    ("modified", S::Time),
                ])),
            ),
        ],
    },
    Tool {
        name: "grep_code",
        args: &[
            ("pattern", S::Line(&["@_\\w+", "fn @\\(", "\\b@\\b"])),
            ("path", S::Path),
            ("case_sensitive", S::Bool),
        ],
        result: &[
            (
                "matches",
                S::Rows(&S::Object(&[
                    ("path", S::Path),
                    ("line", S::Int(2_000)),
                    ("column", S::Int(120)),
                    ("text", CODE),
                ])),
            ),
            ("files_searched", S::Int(5_000)),
        ],
    },
    Tool {
        name: "edit_file",
        args: &[("path", S::Path), ("old_text", CODE), ("new_text", CODE)],
        result: &[
            ("path", S::Path),
            (
                "hunks",
                S::Rows(&S::Object(&[
                    ("start", S::Int(2_000)),
                    ("removed", S::Int(20)),
                    ("added", S::Int(20)),
                    ("preview", CODE),
                ])),
            ),
        ],
    },
    Tool {
        name: "run_tests",
        args: &[
            ("target", S::Word),
            ("filter", S::Maybe(&S::Word)),
            ("jobs", S::Int(16)),
        ],
        result: &[
            ("passed", S::Int(2_000)),
            ("failed", S::Int(5)),
            ("skipped", S::Int(20)),
            (
                "cases",
                S::Rows(&S::Object(&[
                    ("name", S::Line(&["@::@_@", "test_@_@"])),
                    (
                        "outcome",
                        S::OneOf(&["pass", "pass", "pass", "fail", "skip"]),
                    ),
                    ("ms", S::Int(4_000)),
                    ("message", S::Maybe(&S::Text(8))),
                ])),
            ),
        ],
    },
    Tool {
        name: "git_status",
        args: &[("repo", S::Path), ("untracked", S::Bool)],
        result: &[
            ("branch", S::Word),
            ("ahead", S::Int(12)),
            ("behind", S::Int(12)),
            (
                "files",
                S::Rows(&S::Object(&[
                    ("path", S::Path),
                    (
                        "state",
                        S::OneOf(&["modified", "added", "deleted", "renamed"]),
                    ),
                    ("staged", S::Bool),
                ])),
            ),
        ],
    },
    Tool {
        name: "git_diff",
        args: &[("repo", S::Path), ("base", S::Hex), ("head", S::Hex)],
        result: &[(
            "files",
            S::Rows(&S::Object(&[
                ("path", S::Path),
                ("additions", S::Int(400)),
                ("deletions", S::Int(400)),
                ("patch", CODE),
            ])),
        )],
    },
    Tool {
        name: "git_log",
        args: &[
            ("repo", S::Path),
            ("limit", S::Int(100)),
            ("author", S::Maybe(&S::Word)),
        ],
        result: &[(
            "commits",
            S::Rows(&S::Object(&[
                ("id", S::Hex),
                ("author", S::Email),
                ("date", S::Time),
                ("subject", S::Text(9)),
            ])),
        )],
    },
    Tool {
        name: "open_page",
        args: &[
            ("url", S::Url),
            ("wait_ms", S::Int(10_000)),
            (
                "selector",
                S::Maybe(&S::Line(&["#@", ".@ > a", "a[href=\"/@\"]"])),
            ),
        ],
        result: &[
            ("url", S::Url),
            ("title", S::Text(8)),
            ("status", HTTP_STATUS),
            (
                "links",
                S::Rows(&S::Object(&[("text", S::Text(5)), ("href", S::Url)])),
            ),
        ],
    },
    Tool {
        name: "send_message",
        args: &[
            ("channel", S::Id("chn")),
            ("text", S::Text(12)),
            ("thread", S::Maybe(&S::Id("msg"))),
        ],
        result: &[
            ("ok", S::Bool),
            ("message_id", S::Id("msg")),
            (
                "delivered",
                S::Rows(&S::Object(&[
                    ("user", S::Id("usr")),
                    ("at", S::Time),
                    ("read", S::Bool),
                ])),
            ),
        ],
    },
    Tool {
        name: "create_ticket",
        args: &[
            ("title", S::Text(10)),
            ("priority", PRIORITIES),
            ("assignee", S::Maybe(&S::Id("usr"))),
            ("labels", S::Few(&S::Word)),
        ],
        result: &[
            ("id", S::Id("tck")),
            ("created", S::Time),
            (
                "watchers",
                S::Rows(&S::Object(&[
                    ("user", S::Id("usr")),
                    ("role", S::OneOf(&["owner", "member", "guest"])),
                ])),
            ),
        ],
    },
    Tool {
        name: "search_tickets",
        args: &[
            ("query", S::Text(6)),
            ("status", STATES),
            ("limit", S::Int(100)),
        ],
        result: &[
            ("total", S::Int(5_000)),
            (
                "tickets",
                S::Rows(&S::Object(&[
                    ("id", S::Id("tck")),
                    ("title", S::Text(10)),
                    ("status", STATES),
                    ("priority", PRIORITIES),
                    ("updated", S::Time),
                    ("assignee", S::Maybe(&S::Id("usr"))),
                ])),
            ),
        ],
    },
    Tool {
        name: "update_ticket",
        args: &[
            ("id", S::Id("tck")),
            (
                "fields",
                S::Object(&[("status", STATES), ("priority", PRIORITIES)]),
            ),
            ("comment", S::Maybe(&S::Text(12))),
        ],
        result: &[
            ("id", S::Id("tck")),
            ("ok", S::Bool),
            (
                "history",
                S::Rows(&S::Object(&[
                    ("at", S::Time),
                    ("field", S::OneOf(&["status", "priority", "assignee"])),
                    ("from", S::Maybe(&S::Word)),
                    ("to", S::Word),
                ])),
            ),
        ],
    },
    Tool {
        name: "lookup_user",
        args: &[("email", S::Email), ("include_teams", S::Bool)],
        result: &[
            (
                "user",
                S::Object(&[
                    ("id", S::Id("usr")),
                    ("name", S::Word),
                    ("active", S::Bool),
                    ("created", S::Time),
                ]),
            ),
            (
                "teams",
                S::Rows(&S::Object(&[
                    ("id", S::Id("team")),
                    ("name", S::Word),
                    ("owner", S::Bool),
                ])),
            ),
        ],
    },
    Tool {
        name: "list_events",
        args: &[
            ("calendar", S::Id("cal")),
            ("from", S::Time),
            ("to", S::Time),
        ],
        result: &[(
            "events",
            S::Rows(&S::Object(&[
                ("id", S::Id("evt")),
                ("title", S::Text(7)),
                ("start", S::Time),
                ("end", S::Time),
                ("attendees", S::Int(30)),
                ("location", S::Maybe(&S::Word)),
            ])),
        )],
    },
    Tool {
        name: "create_event",
        args: &[
            ("calendar", S::Id("cal")),
            ("title", S::Text(7)),
            ("start", S::Time),
            ("minutes", S::Int(180)),
        ],
        result: &[
            ("id", S::Id("evt")),
            ("link", S::Url),
            (
                "conflicts",
                S::Rows(&S::Object(&[
                    ("id", S::Id("evt")),
                    ("title", S::Text(7)),
                    ("start", S::Time),
                ])),
            ),
        ],
    },
    Tool {
        name: "fetch_logs",
        args: &[
            ("service", S::Word),
            ("level", LEVELS),
            ("since", S::Time),
            ("limit", S::Int(1_000)),
        ],
        result: &[
            ("service", S::Word),
            (
                "entries",
                S::Rows(&S::Object(&[
                    ("time", S::Time),
                    ("level", LEVELS),
                    ("path", S::Path),
                    ("message", S::Line(&LOG_MESSAGES)),
                ])),
            ),
            ("truncated", S::Bool),
        ],
    },
    Tool {
        name: "get_metrics",
        args: &[
            ("service", S::Word),
            (
                "metric",
                S::OneOf(&["cpu", "memory", "latency_ms", "errors"]),
            ),
            ("window_s", S::Int(86_400)),
        ],
        result: &[
            ("unit", S::OneOf(&["percent", "bytes", "ms", "count"])),
            (
                "points",
                S::Rows(&S::Object(&[
                    ("at", S::Time),
                    ("value", S::Int(100_000)),
                    ("tags", S::Object(&[("host", S::Host), ("region", REGIONS)])),
                ])),
            ),
        ],
    },
    Tool {
        name: "deploy_service",
        args: &[
            ("service", S::Word),
            ("version", S::Line(&["v~.~.~", "sha-§"])),
            ("region", REGIONS),
            ("dry_run", S::Bool),
        ],
        result: &[
            ("deploy_id", S::Id("dep")),
            ("state", S::OneOf(&["pending", "running", "succeeded"])),
            (
                "steps",
                S::Rows(&S::Object(&[
                    ("name", S::OneOf(&["build", "push", "migrate", "rollout"])),
                    ("state", S::OneOf(&["ok", "ok", "ok", "failed", "skipped"])),
                    ("started", S::Time),
                    ("seconds", S::Int(600)),
                ])),
            ),
        ],
    },
    Tool {
        name: "restart_service",
        args: &[
            ("service", S::Word),
            ("instance", S::Maybe(&S::Id("ins"))),
            ("force", S::Bool),
        ],
        result: &[
            ("ok", S::Bool),
            (
                "instances",
                S::Rows(&S::Object(&[
                    ("id", S::Id("ins")),
                    ("host", S::Host),
                    ("healthy", S::Bool),
                    ("uptime_s", S::Int(1_000_000)),
                ])),
            ),
        ],
    },
    Tool {
        name: "summarize_document",
        args: &[
            ("document", S::Id("doc")),
            ("max_words", S::Int(800)),
            ("style", S::OneOf(&["bullets", "paragraph"])),
        ],
        result: &[
            ("summary", S::Text(12)),
            (
                "sections",
                S::Rows(&S::Object(&[
                    ("heading", S::Text(5)),
                    ("summary", S::Text(12)),
                    ("words", S::Int(2_000)),
                ])),
            ),
        ],
    },
    Tool {
        name: "translate_text",
        args: &[
            ("text", S::Text(12)),
            ("from", LANGUAGES),
            ("to", LANGUAGES),
        ],
        result: &[
            ("detected", LANGUAGES),
            (
                "segments",
                S::Rows(&S::Object(&[
                    ("source", S::Text(12)),
                    ("target", S::Text(12)),
                    ("confidence", S::Int(100)),
                ])),
            ),
        ],
    },
    Tool {
        name: "run_python",
        args: &[("code", CODE), ("timeout_s", S::Int(120))],
        result: &[
            ("ok", S::Bool),
            ("stdout", S::Text(12)),
            (
                "variables",
                S::Rows(&S::Object(&[
                    ("name", S::Word),
                    ("type", S::OneOf(&["int", "str", "list", "dict", "bool"])),
                    ("preview", CODE),
                ])),
            ),
        ],
    },
    Tool {
        name: "get_config",
        args: &[("namespace", S::Word), ("keys", S::Few(&S::Word))],
        result: &[
            ("namespace", S::Word),
            (
                "entries",
                S::Rows(&S::Object(&[
                    ("key", S::Line(&["@.@", "@.@.@_ms"])),
                    ("value", S::Maybe(&S::Text(5))),
                    ("secret", S::Bool),
                    ("updated", S::Time),
                ])),
            ),
        ],
    },
    Tool {
        name: "vector_search",
        args: &[
            ("collection", S::Word),
            ("query", S::Text(12)),
            ("top_k", S::Int(100)),
            ("include_metadata", S::Bool),
        ],
        result: &[(
            "hits",
            S::Rows(&S::Object(&[
                ("id", S::Id("doc")),
                ("distance", S::Int(1_000)),
                ("text", S::Text(12)),
                (
                    "metadata",
                    S::Object(&[("source", S::Path), ("page", S::Int(300))]),
                ),
            ])),
        )],
    },
];

// ---- The values ----

/// What a result is, by its size.
#[derive(Clone, Copy)]
enum Size {
    Small,
    Medium,
    Large,
}

/// What the values of all calls are drawn from. A tenant's paths, URLs, hosts and ids are made
/// again each time they are used, from the seed, the tenant and their number, so none is held.
struct Pools {
    seed: u64,
    paths: Zipf,
    hosts: Zipf,
    ids: Zipf,
}

impl Pools {
    /// The random numbers of the thing of kind `label` of a tenant whose number follows `zipf`.
    fn pick(&self, label: &str, zipf: &Zipf, tenant: u64, rng: &mut DataRng) -> DataRng {
        let number = zipf.sample(rng) as u64;
        DataRng::new(self.seed, label, tenant * 1_000 + number)
    }

    fn path(&self, tenant: u64, rng: &mut DataRng) -> String {
        let mut own = self.pick("toolcalls path", &self.paths, tenant, rng);
        let (a, b, c) = (draw(&mut own), draw(&mut own), draw(&mut own));
        format!("/srv/{a}/{b}/{c}.{}", own.pick(&EXTENSIONS))
    }

    fn url(&self, tenant: u64, rng: &mut DataRng) -> String {
        let mut own = self.pick("toolcalls url", &self.paths, tenant, rng);
        let (host, a, b) = (draw(&mut own), draw(&mut own), draw(&mut own));
        format!("https://{host}.example.com/{a}/{b}")
    }

    fn host(&self, tenant: u64, rng: &mut DataRng) -> String {
        let mut own = self.pick("toolcalls host", &self.hosts, tenant, rng);
        format!("{}.example.com", draw(&mut own))
    }

    fn id(&self, prefix: &str, tenant: u64, rng: &mut DataRng) -> String {
        let mut own = self.pick(prefix, &self.ids, tenant, rng);
        format!("{prefix}_{:016x}", own.next_u64())
    }
}

/// Writes the JSON of one call.
struct Json<'a> {
    pools: &'a Pools,
    rng: &'a mut DataRng,
    tenant: u64,
    /// When the call started.
    now: i64,
    /// The bytes the result's [`Shape::Rows`] fills it to.
    until: usize,
    /// The number of its entry that is being written, from 1.
    entry: u64,
    out: String,
}

impl Json<'_> {
    fn object(&mut self, fields: &[(&str, Shape)]) {
        self.out.push('{');
        for (i, (key, shape)) in fields.iter().enumerate() {
            if i > 0 {
                self.out.push(',');
            }
            push_json_string(&mut self.out, key);
            self.out.push(':');
            self.value(shape);
        }
        self.out.push('}');
    }

    fn value(&mut self, shape: &Shape) {
        match *shape {
            Shape::Word => push_json_string(&mut self.out, draw(self.rng)),
            Shape::Text(most) => {
                let words = between(self.rng, (2, most)) as usize;
                let text = sentence(self.rng, words);
                push_json_string(&mut self.out, &text);
            }
            Shape::Int(below) => {
                // Writing to a `String` cannot fail.
                let _ = write!(self.out, "{}", self.rng.below(below));
            }
            Shape::Nth => {
                let _ = write!(self.out, "{}", self.entry);
            }
            Shape::Bool => {
                let value = self.rng.chance(1, 2);
                self.out.push_str(if value { "true" } else { "false" });
            }
            Shape::Time => {
                let at = self.now - self.rng.below(PAST_MICROS) as i64;
                self.out.push('"');
                push_iso_time(&mut self.out, at, false);
                self.out.push('"');
            }
            Shape::Path => {
                let path = self.pools.path(self.tenant, self.rng);
                push_json_string(&mut self.out, &path);
            }
            Shape::Url => {
                let url = self.pools.url(self.tenant, self.rng);
                push_json_string(&mut self.out, &url);
            }
            Shape::Host => {
                let host = self.pools.host(self.tenant, self.rng);
                push_json_string(&mut self.out, &host);
            }
            Shape::Email => {
                let (first, last) = (draw(self.rng), draw(self.rng));
                let email = format!("{first}.{last}@example.com");
                push_json_string(&mut self.out, &email);
            }
            Shape::Id(prefix) => {
                let id = self.pools.id(prefix, self.tenant, self.rng);
                push_json_string(&mut self.out, &id);
            }
            Shape::Hex => {
                let _ = write!(self.out, "\"{:08x}\"", self.rng.next_u64() >> 32);
            }
            Shape::Line(templates) => {
                let template = *self.rng.pick(templates);
                let mut line = String::new();
                fill(&mut line, template, self.rng);
                push_json_string(&mut self.out, &line);
            }
            Shape::OneOf(values) => {
                let value = *self.rng.pick(values);
                push_json_string(&mut self.out, value);
            }
            Shape::Number(values) => self.out.push_str(self.rng.pick(values)),
            Shape::Maybe(inner) => {
                if self.rng.chance(NULLS.0, NULLS.1) {
                    self.out.push_str("null");
                } else {
                    self.value(inner);
                }
            }
            Shape::Object(fields) => self.object(fields),
            Shape::Few(item) => {
                self.out.push('[');
                for i in 0..between(self.rng, FEW) {
                    if i > 0 {
                        self.out.push(',');
                    }
                    self.value(item);
                }
                self.out.push(']');
            }
            Shape::Rows(item) => {
                self.out.push('[');
                for entry in 1.. {
                    self.entry = entry;
                    self.value(item);
                    if self.out.len() >= self.until {
                        break;
                    }
                    self.out.push(',');
                }
                self.out.push(']');
            }
        }
    }

    /// A log of at least [`Json::until`] bytes, as one JSON string: lines with a time, a level, a
    /// path and a message.
    fn log(&mut self) {
        let paths: [String; LOG_PATHS] =
            std::array::from_fn(|_| self.pools.path(self.tenant, self.rng));
        let mut at = self.now - self.rng.below(PAST_MICROS) as i64;
        let mut line = String::new();
        self.out.push('"');
        while self.out.len() < self.until {
            line.clear();
            push_iso_time(&mut line, at, true);
            for part in [*self.rng.pick(&LOG_LEVELS), self.rng.pick(&paths)] {
                line.push(' ');
                line.push_str(part);
            }
            line.push(' ');
            let message = *self.rng.pick(&LOG_MESSAGES);
            fill(&mut line, message, self.rng);
            line.push('\n');
            push_json_chars(&mut self.out, &line);
            at += between(self.rng, LOG_GAP_MICROS) as i64;
        }
        self.out.push('"');
    }
}

// ---- The rows ----

/// Where the calls stand in a run.
struct Run {
    group: Group,
    /// The number of the next step.
    step: u64,
    /// When the next step starts.
    starts: i64,
}

struct ToolCallRows {
    groups: Groups,
    run: Option<Run>,
    pools: Pools,
    tools: Zipf,
    rng: DataRng,
    sizes: Deck<Size>,
    medium_bytes: Walk,
    log_bytes: Walk,
}

impl ToolCallRows {
    fn new(seed: u64, rows: u64) -> ToolCallRows {
        let mut rng = DataRng::new(seed, "toolcalls calls", 0);
        ToolCallRows {
            groups: Groups::new(seed, "toolcalls runs", TENANTS, &RUN_LENGTHS, rows),
            run: None,
            pools: Pools {
                seed,
                paths: Zipf::new(PATHS),
                hosts: Zipf::new(HOSTS),
                ids: Zipf::new(IDS),
            },
            tools: Zipf::new(TOOLS.len()),
            medium_bytes: Walk::new(&mut rng),
            log_bytes: Walk::new(&mut rng),
            rng,
            sizes: Deck::new(DataRng::new(seed, "toolcalls sizes", 0), &RESULT_SIZES),
        }
    }

    /// The arguments and the result of a call.
    fn json(&mut self, tool: &Tool, tenant: u64, now: i64) -> (String, String) {
        let size = self.sizes.draw();
        let until = match size {
            Size::Small => quantile(&SMALL_BYTES, (self.rng.next_u64() >> 32) as u32),
            Size::Medium => quantile(&MEDIUM_BYTES, self.medium_bytes.step()),
            Size::Large => quantile(&LOG_BYTES, self.log_bytes.step()),
        };
        let mut json = Json {
            pools: &self.pools,
            rng: &mut self.rng,
            tenant,
            now,
            until: until as usize,
            entry: 0,
            out: String::new(),
        };
        json.object(tool.args);
        let arguments = std::mem::take(&mut json.out);
        match size {
            Size::Small | Size::Medium => json.object(tool.result),
            Size::Large => json.log(),
        }
        (arguments, json.out)
    }
}

impl RowSource for ToolCallRows {
    fn next_row(&mut self, columns: &mut [ColumnVector]) -> Result<bool> {
        let open = self.run.take().filter(|run| run.step < run.group.len);
        let mut run = match open {
            Some(run) => run,
            None => {
                let Some(group) = self.groups.next_group() else {
                    return Ok(false);
                };
                // The id has the milliseconds; the microseconds under them are random.
                let starts = group.start_micros + self.rng.below(1_000) as i64;
                Run {
                    group,
                    step: 0,
                    starts,
                }
            }
        };
        let (group, started) = (run.group, run.starts);
        let tool = &TOOLS[self.tools.sample(&mut self.rng)];
        let outcome = self.rng.below(100);
        let (status, errors, duration) = if outcome < OK_IN_100 {
            let point = (self.rng.next_u64() >> 32) as u32;
            ("ok", None, quantile(&DURATION_MS, point))
        } else if outcome < OK_IN_100 + ERROR_IN_100 {
            let point = (self.rng.next_u64() >> 32) as u32;
            ("error", Some(&ERRORS[..]), quantile(&DURATION_MS, point))
        } else {
            let limit = *self.rng.pick(&TIMEOUT_MS);
            let duration = limit + self.rng.below(TIMEOUT_OVER_MS);
            ("timeout", Some(&TIMEOUTS[..]), duration)
        };
        let error = match errors {
            Some(templates) => {
                let template = *self.rng.pick(templates);
                let mut error = String::new();
                fill(&mut error, template, &mut self.rng);
                Value::Text(error.into())
            }
            None => Value::Null,
        };
        let (arguments, result) = self.json(tool, group.tenant, started);
        push_values(
            columns,
            &[
                Value::I64(group.tenant as i64),
                Value::Uuid(group.id),
                Value::I32(run.step as i32),
                Value::Text(tool.name.into()),
                Value::Text(status.into()),
                Value::TimestampTz(started),
                Value::I32(duration as i32),
                Value::Json(arguments.into()),
                Value::Json(result.into()),
                error,
            ],
        )?;
        run.step += 1;
        run.starts += duration as i64 * 1_000 + between(&mut self.rng, THINK_MICROS) as i64;
        self.run = Some(run);
        Ok(true)
    }
}

/// The calls that agents make to their tools, with arguments and results.
pub struct ToolCalls;

impl Dataset for ToolCalls {
    fn name(&self) -> &str {
        "toolcalls"
    }

    fn kind(&self) -> Kind {
        Kind::Text
    }

    fn is_real(&self) -> bool {
        false
    }

    /// Tenant, run, step, tool, status, when it started, how long it took, arguments, result and
    /// error; the first three are the key, and only the error can be null.
    fn schema(&self) -> Arc<TableSchema> {
        use ColumnType as T;
        let columns = [
            (T::I64, false),
            (T::Uuid, false),
            (T::I32, false),
            (T::Text, false),
            (T::Text, false),
            (T::TimestampTz, false),
            (T::I32, false),
            (T::Json, false),
            (T::Json, false),
            (T::Text, true),
        ];
        schema_of(2, &columns)
    }

    fn clock(&self, scale: Scale) -> Option<WriteClock> {
        let rows = scale.0.saturating_mul(ROWS_PER_MIB);
        Some(clock_on(ColumnId(6), rows))
    }

    fn rows(&self, seed: u64, scale: Scale) -> Result<RowIter<'_>> {
        let rows = rows_of(scale, ROWS_PER_MIB)?;
        let source = ToolCallRows::new(seed, rows);
        Ok(Box::new(Batches::new(self.schema(), source)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::Error;
    use std::collections::HashSet;

    #[test]
    fn scale_0_gives_no_rows_and_no_error() {
        let mut rows = ToolCalls.rows(1, Scale(0)).unwrap();
        assert!(rows.next().is_none());
        assert!(ToolCalls.clock(Scale(0)).unwrap().tick_micros >= 1);
    }

    #[test]
    fn a_scale_of_more_rows_than_we_count_is_refused() {
        let result = ToolCalls.rows(1, Scale(u64::MAX));
        assert!(matches!(result, Err(Error::InvalidArgument(_))));
    }

    #[test]
    fn the_schema_is_valid() {
        ToolCalls.schema().validate().unwrap();
    }

    /// How deep a value can nest, and how many arrays in it can fill a result.
    fn depth_and_rows(shape: &Shape) -> (usize, usize) {
        match shape {
            Shape::Object(fields) => {
                let inner = fields.iter().map(|(_, shape)| depth_and_rows(shape));
                let (depth, rows) =
                    inner.fold((0, 0), |(d, r), (depth, rows)| (d.max(depth), r + rows));
                (1 + depth, rows)
            }
            Shape::Rows(item) => {
                let (depth, rows) = depth_and_rows(item);
                (1 + depth, 1 + rows)
            }
            Shape::Few(item) => {
                let (depth, rows) = depth_and_rows(item);
                assert_eq!(rows, 0, "a short array holds the array that fills");
                (1 + depth, rows)
            }
            Shape::Maybe(inner) => {
                let (depth, rows) = depth_and_rows(inner);
                assert_eq!(rows, 0, "the array that fills can be null");
                (depth, rows)
            }
            _ => (0, 0),
        }
    }

    #[test]
    fn every_tool_has_its_keys_one_array_that_fills_and_at_most_4_levels() {
        let names: HashSet<_> = TOOLS.iter().map(|tool| tool.name).collect();
        assert_eq!((TOOLS.len(), names.len()), (30, 30));
        for tool in &TOOLS {
            for (fields, fills) in [(tool.args, 0), (tool.result, 1)] {
                let keys: HashSet<_> = fields.iter().map(|(key, _)| key).collect();
                assert_eq!(keys.len(), fields.len(), "{}", tool.name);
                let (depth, rows) = depth_and_rows(&Shape::Object(fields));
                assert!(depth <= 4, "{}: {depth} levels", tool.name);
                assert_eq!(rows, fills, "{}", tool.name);
            }
        }
    }

    #[test]
    fn there_are_40_error_messages() {
        let all: HashSet<_> = ERRORS.iter().chain(&TIMEOUTS).collect();
        assert_eq!(all.len(), 40);
    }
}
