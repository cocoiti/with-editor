//! 受け入れテスト: `docs/spec/sync.md` の SYNC-016（人間・エージェント・外部の変更を乱数の順で混ぜても収束し、入れた
//! 文字が消えない）。proptest で操作の列を作り、本体を MCP のクライアントと同期の窓口から操作する。
//!
//! 読み替え（`sync.rs`・`external.rs` と同じ）:
//! - 文書のウィンドウは、yrs の `Doc` を同期の窓口（`DocumentWindows`）に y-sync のメッセージでつないだもの（下の
//!   [`Window`]）。人間が打つ・消すはこの `Doc` を変えること。変えた更新はすぐには送らず、送り待ちの列に積む
//! - 外部の変更は、ファイルを書いてから `DocumentWindows::check_file` を呼ぶこと（監視の知らせを待たない）。帯は
//!   保存の状態の `external_change`、帯の「自分の内容を残す」は `DocumentWindows::keep_mine`
//! - 保存は `DocumentWindows::save`（上書きの確かめになったら `DocumentWindows::overwrite`）
//! - エージェントは 1 つのクライアントから順に呼ぶ。読み直さずに前に読んだ内容（古い見え方）のまま呼ぶこともある
//! - MCP のクライアントは、HTTP の代わりにメモリの中のつながりで本体の MCP のハンドラにつなぐ（[`connect_in_memory`]）
//!
//! 例の受け入れ条件・規則と、このテストで混ぜるものの対応:
//!
//! | 条件・規則 | 例のテスト | このテストで混ぜるもの |
//! |---|---|---|
//! | SYNC-003（別々の節の `replace_section`） | `sync.rs` の `sync_003_...`（同時に 2 つのセッション） | `replace_section` を、ほかの編集と 1 つのクライアントから順に |
//! | SYNC-004（同じ目標の `replace_text`。後の方は `NOT_FOUND`） | `sync.rs` の `sync_004_...` | 古い見え方の `oldText`・アンカーでの呼び出し（`NOT_FOUND`・`AMBIGUOUS` になり、正本が変わらない） |
//! | SYNC-005（置き換える範囲の中に人間が打った文字が残る） | `sync.rs` の `sync_005_...` | 送り待ちの人間の文字がある間のエージェントの置き換え・消す編集（「消えない」で確かめる） |
//! | SYNC-009（送信が失敗しても打った内容が正本に入る） | `e2e/sync.spec.ts` | 途切れ（送り待ちと届け待ちを捨てる）・途切れている間に打つ・つなぎ直し（SyncStep1 から同期し直す） |
//! | SYNC-010（3 回の失敗で帯、つながると消えて正本に入る） | `e2e/sync.spec.ts`（帯） | 途切れている間に打った変更に本体の未保存の印（`set_unsent`）を付け、つなぎ直したあと正本に入ること |
//! | SYNC-011（読めない同期のデータ） | `sync.rs` の `sync_011_...` | 混ぜない（読めるメッセージだけ） |
//! | files.md「外部の変更」の未保存の変更がないとき | `external.rs` の `file_007_...` など | 未保存の変更がない間の外部の変更（取り込む。送り待ちの人間の文字は残る） |
//! | files.md「外部の変更」の未保存で重ならないとき | `external.rs` の `file_093_...` など | 未保存の変更がある間の外部の変更のうち、行が重ならないもの（取り込む） |
//! | files.md「外部の変更」の未保存で重なるとき | `external.rs` の `file_095_...` など | 重なるもの（帯になり取り込まない。その文字は消えてよい。帯は「自分の内容を残す」で閉じる） |
//!
//! 「見て消した」の決め方: 人間の消す操作はウィンドウの内容の、エージェントの編集の成功は呼んだ時点の正本の、
//! 外部の変更は書く前のファイルの内容のうち、操作のあとにない文字を、その操作が見て消した文字とする。外部の変更は
//! 帯になっても含める（ファイルからは消えているので、あとで未保存の変更がなくなってから取り込まれると文書からも消える）。
//! 送り待ちの人間の文字（正本にない）や、届け待ちのエージェントの文字（ウィンドウにない）はどれにも当たらないので、
//! 最後の本文に残っていなければならない。初めの本文の文字にも同じ規則を当てる。
//!
//! 回数は `PROPTEST_CASES`（既定 64）、乱数の種は `PROPTEST_RNG_SEED`（既定は実行ごとに変える）で変えられる。
//! 失敗したら、種・初めの本文・操作の列・ウィンドウと正本の内容・消えた（増えた）文字を出す。失敗した入力は
//! `tests/acceptance/proptest-regressions/sync_property.txt` に書かれ、次から先に流れる。

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    fmt::Write as _,
    fs,
    hash::{BuildHasher, RandomState},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use proptest::{
    prelude::*,
    sample::Index,
    test_runner::{Config, FileFailurePersistence, RngSeed, TestCaseError, TestError, TestRunner},
};
use rmcp::{ServiceExt, model::ClientConfig};
use serde_json::{Value, json};
use with_editor_core::{
    lines,
    mcp::WithEditorServer,
    save::{Checked, Saved},
    sync::{DocumentWindows, Sender},
};
use yrs::{
    Doc, GetString, OffsetKind, Options, ReadTxn, StateVector, Text, TextRef, Transact, Update,
    sync::SyncMessage,
    updates::{decoder::Decode, encoder::Encode},
};

use crate::support::{Client, TestServer, call, path_str};

/// CI で 1 つのテストに流す回数（`PROPTEST_CASES` で変えられる）。
const DEFAULT_CASES: u32 = 64;

/// 失敗した入力の種を残すファイル（コミットする）。
const REGRESSIONS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/acceptance/proptest-regressions/sync_property.txt"
);

#[test]
fn sync_016_random_concurrent_changes_converge_without_losing_characters() {
    run(
        Kind::Text,
        "sync_016_random_concurrent_changes_converge_without_losing_characters",
    );
}

#[test]
fn sync_016_random_concurrent_table_changes_converge_without_losing_characters() {
    run(
        Kind::Table,
        "sync_016_random_concurrent_table_changes_converge_without_losing_characters",
    );
}

/// 文書の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// テキストの文書（`.md`）。
    Text,
    /// 表の文書（`.csv`）。
    Table,
}

impl Kind {
    fn extension(self) -> &'static str {
        match self {
            Self::Text => "md",
            Self::Table => "csv",
        }
    }

    /// 文書の形を作る文字。入れた文字の数え方から除く。
    fn is_structural(self, c: char) -> bool {
        match self {
            Self::Text => matches!(c, '\n' | '#' | ' '),
            Self::Table => matches!(c, '\n' | ','),
        }
    }
}

/// 1 つの場合: 初めの本文と操作の列。
#[derive(Debug, Clone)]
struct Input {
    initial: String,
    ops: Vec<Op>,
}

/// 混ぜる操作。位置などは、実行するときの内容の長さに当てて決める。
#[derive(Debug, Clone)]
enum Op {
    /// 人間がウィンドウで `len` 文字を打つ（正本にはまだ送らない）。
    Type { at: Index, len: usize },
    /// 人間がウィンドウで `len` 文字を消す（0 なら何もしない）。
    Delete { at: Index, len: usize },
    /// ウィンドウの送り待ちのメッセージを、前から `count` 個だけ正本に送る。
    Send { count: usize },
    /// 正本からウィンドウへの届け待ちのメッセージを、前から `count` 個だけウィンドウに入れる。
    Deliver { count: usize },
    /// 同期が途切れる（送り待ちと届け待ちのメッセージは届かない）。
    Cut,
    /// つなぎ直す（SyncStep1 から同期し直す）。
    Reconnect,
    /// エージェントの編集のツールを呼ぶ。`refresh` なら先に読み直す。`base` があれば読んだ版の 1 つを `baseVersion` に渡す。
    Agent {
        tool: Tool,
        refresh: bool,
        base: Option<Index>,
    },
    /// アプリの外でファイルの `delete` 文字を消し、`insert` 文字を入れる。
    External {
        at: Index,
        delete: usize,
        insert: usize,
    },
    /// 人間が保存する。
    Save,
    /// 外部の変更の帯が出ていれば「自分の内容を残す」。
    KeepMine,
}

/// エージェントの編集のツール。
#[derive(Debug, Clone)]
enum Tool {
    ReplaceText {
        at: Index,
        len: usize,
        new: usize,
    },
    InsertText {
        anchor: Anchor,
        at: Index,
        len: usize,
        text: usize,
        newline: bool,
    },
    ReplaceSection {
        heading: Index,
        lines: Vec<usize>,
    },
    SetCells {
        cells: Vec<(Index, Index, usize)>,
    },
    InsertRows {
        position: Position,
        rows: Vec<usize>,
    },
    DeleteRows {
        rows: Vec<Index>,
    },
    InsertColumns {
        position: Position,
        count: usize,
        short: bool,
    },
    DeleteColumns {
        columns: Vec<Index>,
    },
}

#[derive(Debug, Clone, Copy)]
enum Anchor {
    Start,
    End,
    Before,
    After,
    SectionEnd,
}

#[derive(Debug, Clone)]
enum Position {
    Start,
    End,
    Before(Index),
    After(Index),
}

fn run(kind: Kind, name: &'static str) {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_CASES);
    let seed = std::env::var("PROPTEST_RNG_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| RandomState::new().hash_one(name));
    let config = Config {
        cases,
        rng_seed: RngSeed::Fixed(seed),
        failure_persistence: Some(Box::new(FileFailurePersistence::Direct(REGRESSIONS))),
        source_file: Some(file!()),
        test_name: Some(name),
        ..Config::default()
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("非同期の実行環境を作れる");
    let (server, client) = runtime.block_on(async {
        let server = TestServer::start().await.expect("本体を起動できる");
        let client = connect_in_memory(&server).await.expect("MCP でつなげる");
        (server, client)
    });
    let number = AtomicUsize::new(0);
    let mut runner = TestRunner::new(config);
    let result = runner.run(&input(kind), |input| {
        let n = number.fetch_add(1, Ordering::SeqCst);
        runtime.block_on(run_case(&server, &client, kind, n, &input))
    });
    runtime.block_on(async {
        let _ = client.cancel().await;
        let _ = server.stop().await;
    });
    match result {
        Ok(()) => {}
        Err(TestError::Fail(reason, input)) => panic!(
            "{reason}\n\n再現: PROPTEST_RNG_SEED={seed} PROPTEST_CASES={cases} cargo test -p with-editor-core --test acceptance {name}\n\
             操作の列（{} 個）:\n{}",
            input.ops.len(),
            input
                .ops
                .iter()
                .enumerate()
                .map(|(i, op)| format!("  {}: {op:?}", i + 1))
                .collect::<Vec<_>>()
                .join("\n")
        ),
        Err(e) => panic!("{e}\n種: PROPTEST_RNG_SEED={seed}"),
    }
}

/// 本体の MCP のハンドラに、メモリの中のつながり（`tokio::io::duplex`）で MCP のクライアントとしてつなぐ。
/// HTTP でつなぐと、rmcp のクライアントは呼び出しごとに接続を作り直すので、何千回も回すと手元の空きポートが
/// TIME_WAIT で尽きる。HTTP の口そのものは `mcp.rs` の受け入れテストで確かめる。
async fn connect_in_memory(server: &TestServer) -> anyhow::Result<Client> {
    let (server_io, client_io) = tokio::io::duplex(1 << 20);
    let handler = WithEditorServer::new(
        server.registry.clone(),
        server.mcp.sessions().clone(),
        server.mcp.chat().clone(),
        server.mcp.comments().clone(),
        server.port(),
    );
    tokio::spawn(async move {
        if let Ok(running) = handler.serve(server_io).await {
            let _ = running.waiting().await;
        }
    });
    Ok(ClientConfig::default().serve(client_io).await?)
}

// ---- 入力の作り方 ----

/// 初めの本文の文字（どれも 1 回だけ使う）。
fn initial_char(n: usize) -> char {
    char::from_u32(0x4E00 + u32::try_from(n).expect("小さい数")).expect("CJK の文字")
}

fn input(kind: Kind) -> impl Strategy<Value = Input> {
    let initial = match kind {
        Kind::Text => initial_text().boxed(),
        Kind::Table => initial_table().boxed(),
    };
    (initial, prop::collection::vec(op(kind), 1..=40))
        .prop_map(|(initial, ops)| Input { initial, ops })
}

/// テキストの文書の初めの本文（0〜20 行。見出しと本文の行）。
fn initial_text() -> impl Strategy<Value = String> {
    let line = prop_oneof![
        1 => (1..=2usize, 1..=3usize).prop_map(|(level, len)| (Some(level), len)),
        3 => (0..=6usize).prop_map(|len| (None, len)),
    ];
    (prop::collection::vec(line, 0..=20), any::<bool>()).prop_map(|(lines, trailing)| {
        let mut next = 0;
        let mut chars = |len: usize| -> String {
            let s = (next..next + len).map(initial_char).collect();
            next += len;
            s
        };
        let body: Vec<String> = lines
            .into_iter()
            .map(|(level, len)| match level {
                Some(level) => format!("{} {}", "#".repeat(level), chars(len)),
                None => chars(len),
            })
            .collect();
        join_lines(body, trailing)
    })
}

/// 表の文書の初めの本文（0〜20 行、1〜4 列。セルは 0〜3 文字）。
fn initial_table() -> impl Strategy<Value = String> {
    (1..=4usize)
        .prop_flat_map(|columns| {
            (
                prop::collection::vec(prop::collection::vec(0..=3usize, columns), 0..=20),
                any::<bool>(),
            )
        })
        .prop_map(|(rows, trailing)| {
            let mut next = 0;
            let body: Vec<String> = rows
                .into_iter()
                .map(|cells| {
                    cells
                        .into_iter()
                        .map(|len| {
                            let s: String = (next..next + len).map(initial_char).collect();
                            next += len;
                            s
                        })
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .collect();
            join_lines(body, trailing)
        })
}

fn join_lines(lines: Vec<String>, trailing: bool) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut s = lines.join("\n");
    if trailing {
        s.push('\n');
    }
    s
}

fn op(kind: Kind) -> impl Strategy<Value = Op> {
    let agent = (
        tool(kind),
        any::<bool>(),
        prop::option::weighted(0.4, any::<Index>()),
    )
        .prop_map(|(tool, refresh, base)| Op::Agent {
            tool,
            refresh,
            base,
        });
    prop_oneof![
        4 => (any::<Index>(), 1..=5usize).prop_map(|(at, len)| Op::Type { at, len }),
        2 => (any::<Index>(), 0..=10usize).prop_map(|(at, len)| Op::Delete { at, len }),
        3 => (1..=4usize).prop_map(|count| Op::Send { count }),
        3 => (1..=4usize).prop_map(|count| Op::Deliver { count }),
        1 => Just(Op::Cut),
        1 => Just(Op::Reconnect),
        5 => agent,
        2 => (any::<Index>(), 0..=10usize, 0..=5usize)
            .prop_map(|(at, delete, insert)| Op::External { at, delete, insert }),
        1 => Just(Op::Save),
        1 => Just(Op::KeepMine),
    ]
}

fn tool(kind: Kind) -> BoxedStrategy<Tool> {
    let replace_text = (any::<Index>(), 1..=6usize, 0..=4usize)
        .prop_map(|(at, len, new)| Tool::ReplaceText { at, len, new });
    let anchors = match kind {
        Kind::Text => prop_oneof![
            Just(Anchor::Start),
            Just(Anchor::End),
            Just(Anchor::Before),
            Just(Anchor::After),
            Just(Anchor::SectionEnd),
        ]
        .boxed(),
        Kind::Table => prop_oneof![
            Just(Anchor::Start),
            Just(Anchor::End),
            Just(Anchor::Before),
            Just(Anchor::After),
        ]
        .boxed(),
    };
    let insert_text = (
        anchors,
        any::<Index>(),
        1..=6usize,
        1..=4usize,
        any::<bool>(),
    )
        .prop_map(|(anchor, at, len, text, newline)| Tool::InsertText {
            anchor,
            at,
            len,
            text,
            newline,
        });
    match kind {
        Kind::Text => {
            let replace_section = (any::<Index>(), prop::collection::vec(1..=3usize, 0..=3))
                .prop_map(|(heading, lines)| Tool::ReplaceSection { heading, lines });
            prop_oneof![
                2 => replace_text,
                2 => insert_text,
                1 => replace_section,
            ]
            .boxed()
        }
        Kind::Table => {
            let position = prop_oneof![
                Just(Position::Start),
                Just(Position::End),
                any::<Index>().prop_map(Position::Before),
                any::<Index>().prop_map(Position::After),
            ];
            let set_cells =
                prop::collection::vec((any::<Index>(), any::<Index>(), 0..=3usize), 1..=3)
                    .prop_map(|cells| Tool::SetCells { cells });
            let insert_rows = (position.clone(), prop::collection::vec(0..=4usize, 1..=3))
                .prop_map(|(position, rows)| Tool::InsertRows { position, rows });
            let delete_rows = prop::collection::vec(any::<Index>(), 1..=2)
                .prop_map(|rows| Tool::DeleteRows { rows });
            let insert_columns =
                (position, 1..=2usize, any::<bool>()).prop_map(|(position, count, short)| {
                    Tool::InsertColumns {
                        position,
                        count,
                        short,
                    }
                });
            let delete_columns = prop::collection::vec(any::<Index>(), 1..=2)
                .prop_map(|columns| Tool::DeleteColumns { columns });
            prop_oneof![
                1 => replace_text,
                1 => insert_text,
                3 => set_cells,
                2 => insert_rows,
                1 => delete_rows,
                1 => insert_columns,
                1 => delete_columns,
            ]
            .boxed()
        }
    }
}

// ---- 文書のウィンドウ ----

/// 文書のウィンドウの代わり。送り待ち（ウィンドウ → 正本）と届け待ち（正本 → ウィンドウ）のメッセージを持ち、
/// 途切れている間は本体からのメッセージを捨てる。
struct Window {
    label: String,
    doc: Doc,
    text: TextRef,
    inbox: Arc<Mutex<VecDeque<Vec<u8>>>>,
    connected: Arc<AtomicBool>,
    outbox: VecDeque<Vec<u8>>,
    /// 途切れている間に打った・消した変更があり、まだ正本に送り直せていない（本体に未保存の印を出させている）。
    unsent: bool,
}

impl Window {
    fn open(windows: &DocumentWindows, server: &TestServer, path: &std::path::Path) -> Self {
        let opened = windows
            .open(&server.registry, path)
            .expect("文書のウィンドウを開ける");
        let doc = Doc::with_options(Options {
            client_id: yrs::block::ClientID::new(100),
            offset_kind: OffsetKind::Utf16,
            ..Options::default()
        });
        let text = doc.get_or_insert_text("content");
        let mut window = Self {
            label: opened.label,
            doc,
            text,
            inbox: Arc::new(Mutex::new(VecDeque::new())),
            connected: Arc::new(AtomicBool::new(false)),
            outbox: VecDeque::new(),
            unsent: false,
        };
        window.reconnect(windows).expect("つなげる");
        window
    }

    fn sender(&self) -> Sender {
        let inbox = self.inbox.clone();
        let connected = self.connected.clone();
        Arc::new(move |bytes: Vec<u8>| {
            if connected.load(Ordering::SeqCst) {
                inbox.lock().unwrap().push_back(bytes);
            }
        })
    }

    fn content(&self) -> String {
        self.text.get_string(&self.doc.transact())
    }

    fn is_connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    /// 窓口につなぎ直し、SyncStep1 を送る（画面のつなぎ直しと同じ）。
    fn reconnect(&mut self, windows: &DocumentWindows) -> Result<(), String> {
        self.connected.store(true, Ordering::SeqCst);
        windows
            .connect(&self.label, self.sender())
            .map_err(|e| e.to_string())?;
        let step1 = SyncMessage::SyncStep1(self.doc.transact().state_vector());
        windows
            .receive(&self.label, &step1.encode_v1())
            .map_err(|e| e.to_string())
    }

    fn cut(&mut self) {
        self.connected.store(false, Ordering::SeqCst);
        self.inbox.lock().unwrap().clear();
        self.outbox.clear();
    }

    /// 人間の変更 `edit` をウィンドウの `Doc` に入れ、つながっていれば送り待ちに積む。途切れていれば送れないので、
    /// 本体に未保存の印を出させる。
    fn edit(
        &mut self,
        windows: &DocumentWindows,
        edit: impl FnOnce(&TextRef, &mut yrs::TransactionMut),
    ) {
        let before: StateVector = self.doc.transact().state_vector();
        {
            let mut txn = self.doc.transact_mut();
            edit(&self.text, &mut txn);
        }
        let update = self.doc.transact().encode_diff_v1(&before);
        if self.is_connected() {
            self.outbox
                .push_back(SyncMessage::Update(update).encode_v1());
        } else if !self.unsent {
            self.unsent = true;
            windows.set_unsent(&self.label, true);
        }
    }

    /// 送り待ちを前から `count` 個送る。つなぎ直したあとの SyncStep2 を送ったら、未保存の印の知らせを消す。
    fn send(&mut self, windows: &DocumentWindows, count: usize) -> Result<(), String> {
        for _ in 0..count {
            let Some(message) = self.outbox.pop_front() else {
                break;
            };
            windows
                .receive(&self.label, &message)
                .map_err(|e| format!("正本がウィンドウのメッセージを受け取れない: {e}"))?;
            if self.unsent
                && matches!(
                    SyncMessage::decode_v1(&message),
                    Ok(SyncMessage::SyncStep2(_))
                )
            {
                self.unsent = false;
                windows.set_unsent(&self.label, false);
            }
        }
        Ok(())
    }

    /// 届け待ちを前から `count` 個入れる。SyncStep1 には SyncStep2 を送り待ちに積んで返す。
    fn deliver(&mut self, count: usize) -> Result<(), String> {
        for _ in 0..count {
            let Some(message) = self.inbox.lock().unwrap().pop_front() else {
                break;
            };
            match SyncMessage::decode_v1(&message).map_err(|e| e.to_string())? {
                SyncMessage::SyncStep1(sv) => {
                    let diff = self.doc.transact().encode_diff_v1(&sv);
                    self.outbox
                        .push_back(SyncMessage::SyncStep2(diff).encode_v1());
                }
                SyncMessage::SyncStep2(update) | SyncMessage::Update(update) => {
                    let update = Update::decode_v1(&update).map_err(|e| e.to_string())?;
                    self.doc
                        .transact_mut()
                        .apply_update(update)
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        Ok(())
    }

    /// つながっていなければつなぎ直し、送り待ちと届け待ちがなくなるまで送り届ける。
    fn settle(&mut self, windows: &DocumentWindows) -> Result<(), String> {
        if !self.is_connected() {
            self.reconnect(windows)?;
        }
        for _ in 0..100 {
            if self.outbox.is_empty() && self.inbox.lock().unwrap().is_empty() {
                if self.unsent {
                    self.unsent = false;
                    windows.set_unsent(&self.label, false);
                }
                return Ok(());
            }
            self.send(windows, usize::MAX)?;
            self.deliver(usize::MAX)?;
        }
        Err("送り届けが終わらない".to_owned())
    }
}

/// `s` の `chars` 文字目の UTF-16 の位置。
fn utf16_at(s: &str, chars: usize) -> u32 {
    s.chars()
        .take(chars)
        .map(|c| u32::try_from(c.len_utf16()).expect("1 文字の長さ"))
        .sum()
}

/// 文字の部分（`start` 文字目から `len` 文字）。
fn char_slice(s: &str, start: usize, len: usize) -> String {
    s.chars().skip(start).take(len).collect()
}

// ---- 1 つの場合の実行 ----

/// 新しい文字（どの操作も 1 回だけ使う）を配る。4 つに 1 つは UTF-16 で 2 つ分の文字にする。
#[derive(Default)]
struct Fresh {
    next: u32,
    all: BTreeSet<char>,
}

impl Fresh {
    fn take(&mut self, len: usize) -> String {
        (0..len)
            .map(|_| {
                let n = self.next;
                self.next += 1;
                let c = if n % 4 == 3 {
                    char::from_u32(0x20000 + n / 4).expect("CJK 拡張 B の文字")
                } else {
                    char::from_u32(0xAC00 + n).expect("ハングルの音節")
                };
                self.all.insert(c);
                c
            })
            .collect()
    }
}

/// エージェントが最後に読んだ内容（古いことがある）と、読んだ・編集した結果の版。
#[derive(Default)]
struct AgentView {
    read: bool,
    text: String,
    rows: Vec<Vec<String>>,
    column_count: usize,
    versions: Vec<u64>,
}

/// 成功したら確かめる、表のツールで入れた・書いた値。
enum Expect {
    None,
    Cells(Vec<(usize, usize, String)>),
    Rows(Vec<Vec<String>>),
    Columns(Vec<Vec<String>>),
}

struct Case<'a> {
    client: &'a Client,
    kind: Kind,
    path: PathBuf,
    windows: DocumentWindows,
    window: Window,
    fresh: Fresh,
    agent: AgentView,
    /// 操作が見て消した文字。
    seen_deleted: BTreeSet<char>,
    /// エラーで断られた呼び出しが入れようとした文字。
    rejected: BTreeSet<char>,
    /// 帯になった外部の変更が入れようとした文字。
    bannered: BTreeSet<char>,
    /// 実行した操作と結果の記録（失敗の出力に出す）。
    log: Vec<String>,
}

async fn run_case(
    server: &TestServer,
    client: &Client,
    kind: Kind,
    number: usize,
    input: &Input,
) -> Result<(), TestCaseError> {
    let path = server
        .write(
            &format!("case-{number}.{}", kind.extension()),
            &input.initial,
        )
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
    let windows = DocumentWindows::new().without_watching();
    let window = Window::open(&windows, server, &path);
    let label = window.label.clone();
    let mut case = Case {
        client,
        kind,
        path,
        windows,
        window,
        fresh: Fresh::default(),
        agent: AgentView::default(),
        seen_deleted: BTreeSet::new(),
        rejected: BTreeSet::new(),
        bannered: BTreeSet::new(),
        log: Vec::new(),
    };
    let result = case.run(input).await;
    let windows = case.windows.clone();
    windows.close(&server.registry, &label);
    result.map_err(TestCaseError::fail)
}

impl Case<'_> {
    fn canonical(&self) -> String {
        self.windows
            .document(&self.window.label)
            .expect("開いている")
            .content()
    }

    async fn run(&mut self, input: &Input) -> Result<(), String> {
        for (i, op) in input.ops.iter().enumerate() {
            let before = self.log.len();
            if let Err(e) = self.apply(op).await {
                return Err(self.report(input, &format!("{} 個目の操作 {op:?} で: {e}", i + 1)));
            }
            if self.log.len() == before {
                self.log.push(format!("{op:?}"));
            }
        }
        if let Err(e) = self.window.settle(&self.windows) {
            return Err(self.report(input, &e));
        }
        match self.check(input).await {
            Ok(()) => Ok(()),
            Err(e) => Err(self.report(input, &e)),
        }
    }

    /// 失敗の出力: 理由・初めの本文・実行した操作・ウィンドウと正本の内容。
    fn report(&self, input: &Input, reason: &str) -> String {
        let mut s = format!("{reason}\n初めの本文: {:?}\n実行した操作:\n", input.initial);
        for (i, line) in self.log.iter().enumerate() {
            let _ = writeln!(s, "  {}: {line}", i + 1);
        }
        let _ = write!(
            s,
            "ウィンドウ: {:?}\n正本: {:?}",
            self.window.content(),
            self.canonical()
        );
        s
    }

    async fn apply(&mut self, op: &Op) -> Result<(), String> {
        match op {
            Op::Type { at, len } => {
                let content = self.window.content();
                let n = content.chars().count();
                let index = utf16_at(&content, at.index(n + 1));
                let s = self.fresh.take(*len);
                self.log.push(format!("人間が {index} に {s:?} を打つ"));
                self.window
                    .edit(&self.windows, |text, txn| text.insert(txn, index, &s));
            }
            Op::Delete { at, len } => {
                let content = self.window.content();
                let n = content.chars().count();
                if n == 0 || *len == 0 {
                    return Ok(());
                }
                let start = at.index(n);
                let len = (*len).min(n - start);
                let removed = char_slice(&content, start, len);
                self.seen_deleted.extend(removed.chars());
                let from = utf16_at(&content, start);
                let to = utf16_at(&content, start + len);
                self.log.push(format!("人間が {removed:?} を消す"));
                self.window.edit(&self.windows, |text, txn| {
                    text.remove_range(txn, from, to - from)
                });
            }
            Op::Send { count } => self.window.send(&self.windows, *count)?,
            Op::Deliver { count } => self.window.deliver(*count)?,
            Op::Cut => self.window.cut(),
            Op::Reconnect => {
                if !self.window.is_connected() {
                    self.window.reconnect(&self.windows)?;
                }
            }
            Op::Agent {
                tool,
                refresh,
                base,
            } => self.agent(tool, *refresh, base.as_ref()).await?,
            Op::External { at, delete, insert } => self.external(at, *delete, *insert)?,
            Op::Save => match self.windows.save(&self.window.label) {
                Ok(Saved::Written) => {}
                Ok(Saved::NeedsConfirmation) => {
                    self.log
                        .push("保存 → 上書きの確かめで「上書き保存」".to_owned());
                    self.windows
                        .overwrite(&self.window.label)
                        .map_err(|e| e.to_string())?;
                }
                Err(e) => return Err(format!("保存できない: {e}")),
            },
            Op::KeepMine => {
                let status = self
                    .windows
                    .save_status(&self.window.label)
                    .expect("開いている");
                if status.external_change {
                    self.log.push("帯の「自分の内容を残す」".to_owned());
                    self.windows.keep_mine(&self.window.label);
                }
            }
        }
        Ok(())
    }

    /// アプリの外で、ファイルの内容の一部を消して新しい文字を入れ、監視の知らせの代わりに確かめさせる。
    fn external(&mut self, at: &Index, delete: usize, insert: usize) -> Result<(), String> {
        let before = fs::read_to_string(&self.path).map_err(|e| e.to_string())?;
        let n = before.chars().count();
        let start = at.index(n + 1);
        let delete = delete.min(n - start);
        let inserted = self.fresh.take(insert);
        let after: String = before
            .chars()
            .take(start)
            .chain(inserted.chars())
            .chain(before.chars().skip(start + delete))
            .collect();
        fs::write(&self.path, &after).map_err(|e| e.to_string())?;
        let unsaved = self.canonical() != before;
        let checked = self.windows.check_file(&self.window.label);
        self.log.push(format!(
            "外部の変更（未保存の変更が{}）: {:?} を {inserted:?} に → {checked:?}",
            if unsaved { "ある" } else { "ない" },
            char_slice(&before, start, delete)
        ));
        // 帯になっても、ファイルからは消えている。あとで未保存の変更がなくなってから取り込まれると、文書からも消える。
        self.seen_deleted
            .extend(char_slice(&before, start, delete).chars());
        match checked {
            Some(Checked::Imported) => {}
            Some(Checked::Asked) => self.bannered.extend(inserted.chars()),
            Some(Checked::Unchanged) if inserted.is_empty() => {}
            other => return Err(format!("外部の変更を確かめた結果が思いがけない: {other:?}")),
        }
        Ok(())
    }

    /// エージェントが読む（`read_document`、表の文書では `read_table` も）。
    async fn read(&mut self) -> Result<(), String> {
        let read = self
            .tool("read_document", json!({"path": path_str(&self.path)}))
            .await?;
        let value = read.map_err(|e| format!("read_document がエラー: {e}"))?;
        self.agent.text = strip_line_numbers(value["content"].as_str().unwrap_or_default());
        self.agent.versions.extend(value["version"].as_u64());
        if self.kind == Kind::Table {
            let table = self.read_table().await?;
            self.agent.rows = table.rows;
            self.agent.column_count = table.column_count;
            self.agent.versions.push(table.version);
        }
        self.agent.read = true;
        Ok(())
    }

    async fn read_table(&self) -> Result<Table, String> {
        let value = self
            .tool("read_table", json!({"path": path_str(&self.path)}))
            .await?
            .map_err(|e| format!("read_table がエラー: {e}"))?;
        let rows = value["rows"]
            .as_array()
            .ok_or("rows がない")?
            .iter()
            .map(|row| {
                row.as_array()
                    .map(|cells| {
                        cells
                            .iter()
                            .map(|c| c.as_str().unwrap_or_default().to_owned())
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .collect();
        Ok(Table {
            rows,
            column_count: value["columnCount"].as_u64().unwrap_or(0) as usize,
            version: value["version"].as_u64().unwrap_or(0),
        })
    }

    /// ツールを呼ぶ。成功なら `structuredContent`、ツールのエラーなら text の内容を返す。
    async fn tool(&self, name: &str, arguments: Value) -> Result<Result<Value, String>, String> {
        let result = call(self.client, name, arguments)
            .await
            .map_err(|e| format!("{name} を呼べない: {e}"))?;
        if result.is_error == Some(true) {
            let text = result
                .content
                .first()
                .and_then(|c| c.as_text())
                .map(|t| t.text.clone())
                .unwrap_or_default();
            return Ok(Err(text));
        }
        Ok(Ok(result.structured_content.unwrap_or(Value::Null)))
    }

    async fn agent(
        &mut self,
        tool: &Tool,
        refresh: bool,
        base: Option<&Index>,
    ) -> Result<(), String> {
        if refresh || !self.agent.read {
            self.read().await?;
        }
        let fresh_before = self.fresh.all.clone();
        let (name, mut arguments, expect) = self.resolve(tool);
        let base_version = match base {
            Some(index) if !self.agent.versions.is_empty() => {
                Some(self.agent.versions[index.index(self.agent.versions.len())])
            }
            _ => None,
        };
        if let Some(version) = base_version {
            arguments["baseVersion"] = json!(version);
        }
        let inserted: BTreeSet<char> = self.fresh.all.difference(&fresh_before).copied().collect();
        let before = self.canonical();
        let result = self.tool(name, arguments.clone()).await?;
        let after = self.canonical();
        match result {
            Err(error) => {
                self.log.push(format!("{name} {arguments} → {error}"));
                if before != after {
                    return Err(format!(
                        "エラーの呼び出しの前後で正本が変わった: {before:?} → {after:?}"
                    ));
                }
                self.rejected.extend(inserted);
            }
            Ok(value) => {
                self.log.push(format!("{name} {arguments} → {value}"));
                let remaining: BTreeSet<char> = after.chars().collect();
                self.seen_deleted
                    .extend(before.chars().filter(|c| !remaining.contains(c)));
                self.agent.versions.extend(value["version"].as_u64());
                self.check_table(name, &value, expect).await?;
            }
        }
        Ok(())
    }

    /// 表のツールが成功した直後の `read_table` で、入れた・書いた値が結果の範囲にあるか。
    async fn check_table(&self, name: &str, value: &Value, expect: Expect) -> Result<(), String> {
        let number = |key: &str| value[key].as_u64().map(|n| n as usize);
        let cell = |rows: &[Vec<String>], row: usize, column: usize| -> String {
            rows.get(row)
                .and_then(|r| r.get(column))
                .cloned()
                .unwrap_or_default()
        };
        let fail = |what: &str, table: &Table| {
            Err(format!(
                "{name} のあとの read_table に {what} がない: 結果 {value}、表 {:?}",
                table.rows
            ))
        };
        match expect {
            Expect::None => Ok(()),
            Expect::Cells(cells) => {
                let table = self.read_table().await?;
                let (start, end) = (
                    number("startRow").unwrap_or(0),
                    number("endRow").unwrap_or(0),
                );
                for (row, column, written) in cells {
                    if row < start || row > end || cell(&table.rows, row - 1, column - 1) != written
                    {
                        return fail(&format!("{row} 行 {column} 列の {written:?}"), &table);
                    }
                }
                Ok(())
            }
            Expect::Rows(rows) => {
                let table = self.read_table().await?;
                let (start, end) = (
                    number("startRow").unwrap_or(0),
                    number("endRow").unwrap_or(0),
                );
                if start == 0 || end + 1 != start + rows.len() {
                    return fail("入れた行の範囲", &table);
                }
                for (i, values) in rows.iter().enumerate() {
                    let row = start - 1 + i;
                    let width = table.column_count.max(values.len());
                    for column in 0..width {
                        let expected = values.get(column).cloned().unwrap_or_default();
                        if cell(&table.rows, row, column) != expected {
                            return fail(&format!("{} 行目の {values:?}", row + 1), &table);
                        }
                    }
                }
                Ok(())
            }
            Expect::Columns(columns) => {
                let table = self.read_table().await?;
                let (start, end) = (
                    number("startColumn").unwrap_or(0),
                    number("endColumn").unwrap_or(0),
                );
                if start == 0 || end + 1 != start + columns.len() {
                    return fail("入れた列の範囲", &table);
                }
                for (j, values) in columns.iter().enumerate() {
                    for row in 0..table.rows.len() {
                        let expected = values.get(row).cloned().unwrap_or_default();
                        if cell(&table.rows, row, start - 1 + j) != expected {
                            return fail(&format!("{} 列目の {values:?}", start + j), &table);
                        }
                    }
                }
                Ok(())
            }
        }
    }

    /// 操作を、エージェントの見え方（最後に読んだ内容）に当てて、ツールの名前と入力にする。
    fn resolve(&mut self, tool: &Tool) -> (&'static str, Value, Expect) {
        let path = path_str(&self.path);
        let text = self.agent.text.clone();
        let n = text.chars().count();
        // 見え方の中の `len` 文字の部分（見え方が空なら、どこにもない文字）。
        let pick = |at: &Index, len: usize| -> String {
            if n == 0 {
                return "無".to_owned();
            }
            let start = at.index(n);
            char_slice(&text, start, len.min(n - start))
        };
        match tool {
            Tool::ReplaceText { at, len, new } => {
                let old = pick(at, *len);
                let new = self.fresh.take(*new);
                (
                    "replace_text",
                    json!({"path": path, "oldText": old, "newText": new}),
                    Expect::None,
                )
            }
            Tool::InsertText {
                anchor,
                at,
                len,
                text: count,
                newline,
            } => {
                let mut inserted = self.fresh.take(*count);
                if *newline {
                    inserted.push('\n');
                }
                let mut arguments = json!({"path": path, "text": inserted});
                match anchor {
                    Anchor::Start => arguments["at"] = json!("start"),
                    Anchor::End => arguments["at"] = json!("end"),
                    Anchor::Before => arguments["before"] = json!(pick(at, *len)),
                    Anchor::After => arguments["after"] = json!(pick(at, *len)),
                    Anchor::SectionEnd => {
                        arguments["sectionEnd"] = json!(pick_heading(&text, at));
                    }
                }
                ("insert_text", arguments, Expect::None)
            }
            Tool::ReplaceSection { heading, lines } => {
                let content: String = lines
                    .iter()
                    .map(|len| format!("{}\n", self.fresh.take(*len)))
                    .collect();
                (
                    "replace_section",
                    json!({"path": path, "heading": pick_heading(&text, heading), "content": content}),
                    Expect::None,
                )
            }
            Tool::SetCells { cells } => {
                let rows = self.agent.rows.len().max(1);
                let columns = self.agent.column_count.max(1);
                let mut seen = BTreeSet::new();
                let mut inputs = Vec::new();
                let mut written = Vec::new();
                for (row, column, len) in cells {
                    let (row, column) = (row.index(rows), column.index(columns));
                    if !seen.insert((row, column)) {
                        continue;
                    }
                    let old = self.view_cell(row, column);
                    let value = self.fresh.take(*len);
                    inputs.push(json!({"row": row + 1, "column": column + 1, "oldValue": old, "value": value}));
                    written.push((row + 1, column + 1, value));
                }
                (
                    "set_cells",
                    json!({"path": path, "cells": inputs}),
                    Expect::Cells(written),
                )
            }
            Tool::InsertRows { position, rows } => {
                let width = self.agent.column_count;
                let values: Vec<Vec<String>> = rows
                    .iter()
                    .map(|len| (0..width.min(*len)).map(|_| self.fresh.take(1)).collect())
                    .collect();
                let mut arguments = json!({"path": path, "rows": values});
                self.row_position(&mut arguments, position);
                ("insert_rows", arguments, Expect::Rows(values))
            }
            Tool::DeleteRows { rows } => {
                let count = self.agent.rows.len().max(1);
                let picked: BTreeSet<usize> = rows.iter().map(|r| r.index(count)).collect();
                let refs: Vec<Value> = picked
                    .into_iter()
                    .map(|row| json!({"row": row + 1, "values": self.view_row(row)}))
                    .collect();
                (
                    "delete_rows",
                    json!({"path": path, "rows": refs}),
                    Expect::None,
                )
            }
            Tool::InsertColumns {
                position,
                count,
                short,
            } => {
                let height = self.agent.rows.len().saturating_sub(usize::from(*short));
                let values: Vec<Vec<String>> = (0..*count)
                    .map(|_| (0..height).map(|_| self.fresh.take(1)).collect())
                    .collect();
                let mut arguments = json!({"path": path, "columns": values});
                self.column_position(&mut arguments, position);
                ("insert_columns", arguments, Expect::Columns(values))
            }
            Tool::DeleteColumns { columns } => {
                let count = self.agent.column_count.max(1);
                let picked: BTreeSet<usize> = columns.iter().map(|c| c.index(count)).collect();
                let refs: Vec<Value> = picked
                    .into_iter()
                    .map(|column| {
                        json!({"column": column + 1, "firstRowValue": self.view_cell(0, column)})
                    })
                    .collect();
                (
                    "delete_columns",
                    json!({"path": path, "columns": refs}),
                    Expect::None,
                )
            }
        }
    }

    fn view_cell(&self, row: usize, column: usize) -> String {
        self.agent
            .rows
            .get(row)
            .and_then(|r| r.get(column))
            .cloned()
            .unwrap_or_default()
    }

    fn view_row(&self, row: usize) -> Vec<String> {
        self.agent.rows.get(row).cloned().unwrap_or_default()
    }

    fn row_position(&self, arguments: &mut Value, position: &Position) {
        let count = self.agent.rows.len().max(1);
        match position {
            Position::Start => arguments["at"] = json!("start"),
            Position::End => arguments["at"] = json!("end"),
            Position::Before(i) => {
                let row = i.index(count);
                arguments["before"] = json!({"row": row + 1, "values": self.view_row(row)});
            }
            Position::After(i) => {
                let row = i.index(count);
                arguments["after"] = json!({"row": row + 1, "values": self.view_row(row)});
            }
        }
    }

    fn column_position(&self, arguments: &mut Value, position: &Position) {
        let count = self.agent.column_count.max(1);
        match position {
            Position::Start => arguments["at"] = json!("start"),
            Position::End => arguments["at"] = json!("end"),
            Position::Before(i) => {
                let column = i.index(count);
                arguments["before"] =
                    json!({"column": column + 1, "firstRowValue": self.view_cell(0, column)});
            }
            Position::After(i) => {
                let column = i.index(count);
                arguments["after"] =
                    json!({"column": column + 1, "firstRowValue": self.view_cell(0, column)});
            }
        }
    }

    /// すべてを送り届けたあと: 収束していて、入れた文字が規則のとおりに残っているか。
    async fn check(&self, input: &Input) -> Result<(), String> {
        let canonical = self.canonical();
        let window = self.window.content();
        if window != canonical {
            return Err("ウィンドウと正本が収束しない".to_owned());
        }
        let read = self
            .tool("read_document", json!({"path": path_str(&self.path)}))
            .await?
            .map_err(|e| format!("read_document がエラー: {e}"))?;
        let read = strip_line_numbers(read["content"].as_str().unwrap_or_default());
        if read != lines::split(&canonical).join("\n") {
            return Err(format!("read_document の内容が正本と違う: {read:?}"));
        }

        let mut counts: HashMap<char, usize> = HashMap::new();
        for c in canonical.chars().filter(|c| !self.kind.is_structural(*c)) {
            *counts.entry(c).or_default() += 1;
        }
        let initial: BTreeSet<char> = input
            .initial
            .chars()
            .filter(|c| !self.kind.is_structural(*c))
            .collect();
        let duplicated: BTreeSet<char> = counts
            .iter()
            .filter(|(_, n)| **n > 1)
            .map(|(c, _)| *c)
            .collect();
        let unknown: BTreeSet<char> = counts
            .keys()
            .filter(|c| !initial.contains(c) && !self.fresh.all.contains(c))
            .copied()
            .collect();
        let lost: BTreeSet<char> = initial
            .iter()
            .chain(self.fresh.all.iter())
            .filter(|c| {
                !counts.contains_key(c)
                    && !self.seen_deleted.contains(c)
                    && !self.rejected.contains(c)
                    && !self.bannered.contains(c)
            })
            .copied()
            .collect();
        if duplicated.is_empty() && unknown.is_empty() && lost.is_empty() {
            return Ok(());
        }
        Err(format!(
            "入れた文字が規則のとおりに残らない: 消えた {:?}・2 回以上出た {:?}・入れていない {:?}",
            lost.iter().collect::<String>(),
            duplicated.iter().collect::<String>(),
            unknown.iter().collect::<String>()
        ))
    }
}

struct Table {
    rows: Vec<Vec<String>>,
    column_count: usize,
    version: u64,
}

/// `read_document` の `content` から、各行の行番号とタブを除く。
fn strip_line_numbers(content: &str) -> String {
    content
        .split('\n')
        .map(|line| line.split_once('\t').map_or(line, |(_, rest)| rest))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 見え方の中の見出しの文の 1 つ（なければ、どこにもない見出し）。
fn pick_heading(text: &str, at: &Index) -> String {
    let headings: Vec<&str> = text
        .lines()
        .filter_map(|line| {
            let rest = line.trim_start_matches('#');
            let level = line.len() - rest.len();
            ((1..=6).contains(&level) && rest.starts_with(' '))
                .then(|| rest.trim())
                .filter(|h| !h.is_empty())
        })
        .collect();
    if headings.is_empty() {
        return "無い見出し".to_owned();
    }
    headings[at.index(headings.len())].to_owned()
}

#[test]
fn read_document_line_numbers_are_stripped() {
    assert_eq!(strip_line_numbers("1\t一\n2\t\n3\t三"), "一\n\n三");
    assert_eq!(strip_line_numbers("1\t"), "");
}

#[test]
fn headings_are_picked_from_atx_lines_only() {
    use proptest::strategy::ValueTree;
    let mut runner = TestRunner::deterministic();
    let mut index = || any::<Index>().new_tree(&mut runner).unwrap().current();
    let text = "# 一\n本文\n## 二 \n#タグ\n#\n";
    let picked: BTreeSet<String> = (0..64).map(|_| pick_heading(text, &index())).collect();
    assert_eq!(picked, ["一", "二"].map(str::to_owned).into());
    assert_eq!(pick_heading("本文\n", &index()), "無い見出し");
}

#[test]
fn fresh_characters_are_never_reused() {
    let mut fresh = Fresh::default();
    let s = fresh.take(400);
    assert_eq!(s.chars().count(), 400);
    assert_eq!(fresh.all.len(), 400);
    assert!(
        s.chars().any(|c| c.len_utf16() == 2),
        "UTF-16 で 2 つ分の文字も混ぜる"
    );
}
