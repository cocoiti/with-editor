//! 受け入れテスト: `docs/spec/sync.md` のエージェントの編集の時点と、複数のエージェントの編集の順。
//!
//! 「同時に」は、2 つのセッションから `tokio::join!` で同時に呼ぶことに読み替える。

use serde_json::json;

use crate::support::{TestServer, call, error_text, path_str, structured};

#[tokio::test]
async fn sync_003_concurrent_replace_section_on_different_sections_both_apply() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.open("a.md", "# 企画\n## 目的\n古い目的\n## リスク\n古いリスク\n")?;
    let first = server.connect_as("first").await?;
    let second = server.connect_as("second").await?;

    let (purpose, risk) = tokio::join!(
        call(
            &first,
            "replace_section",
            json!({"path": path_str(&a), "heading": "目的", "content": "新しい目的\n"}),
        ),
        call(
            &second,
            "replace_section",
            json!({"path": path_str(&a), "heading": "リスク", "content": "新しいリスク\n"}),
        ),
    );

    structured(&purpose?);
    structured(&risk?);
    assert_eq!(
        server.registry.find(&a).unwrap().content(),
        "# 企画\n## 目的\n新しい目的\n## リスク\n新しいリスク\n"
    );
    first.cancel().await?;
    second.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn sync_004_concurrent_replace_text_of_same_anchor_only_first_succeeds() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.open("a.md", "# 企画\n目標\n")?;
    let first = server.connect_as("first").await?;
    let second = server.connect_as("second").await?;

    let (one, two) = tokio::join!(
        call(
            &first,
            "replace_text",
            json!({"path": path_str(&a), "oldText": "目標", "newText": "一の目的"}),
        ),
        call(
            &second,
            "replace_text",
            json!({"path": path_str(&a), "oldText": "目標", "newText": "二の目的"}),
        ),
    );
    let (one, two) = (one?, two?);

    // どちらが先に受け取られるかは決まらないので、成功した方を先とする。
    let (winner, loser) = match (one.is_error, two.is_error) {
        (Some(true), _) => ("二の目的", &one),
        (_, Some(true)) => ("一の目的", &two),
        _ => panic!("片方だけが成功する: {one:?} {two:?}"),
    };
    let error = error_text(loser);
    assert!(error.starts_with("NOT_FOUND: "), "{error}");
    assert_eq!(
        server.registry.find(&a).unwrap().content(),
        format!("# 企画\n{winner}\n")
    );
    // 記録は成功した 1 回だけ。
    assert_eq!(
        server.registry.find(&a).unwrap().lock().agent_edits().len(),
        1
    );
    first.cancel().await?;
    second.cancel().await?;
    server.stop().await
}
