//! 受け入れテストの最小の例。SPEC の受け入れ条件はまだ当てていない（骨組みの確かめ）。

use crate::support::TestServer;
use with_editor_core::mcp::SERVER_NAME;

#[tokio::test]
async fn mcp_client_connects_and_lists_tools() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let client = server.connect().await?;

    let info = client.peer_info().expect("initialize の応答がある");
    let server_name = info.server_info.as_ref().map(|i| i.name.as_str());
    assert_eq!(server_name, Some(SERVER_NAME));
    let tools = client.list_all_tools().await?;
    assert!(tools.is_empty());

    client.cancel().await?;
    server.stop().await
}
