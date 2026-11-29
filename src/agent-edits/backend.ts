import { invoke } from "@tauri-apps/api/core";
import type { AgentEditsSnapshot } from "./store";

/** 本体のコマンドの名前（src-tauri/src/commands/agent_edits.rs）。 */
export const AGENT_EDITS_CONNECT = "agent_edits_connect";

/** 本体が送るイベント（src-tauri/src/commands/agent_edits.rs）。 */
export const AGENT_SESSION_STARTED = "agent-session-started";
export const AGENT_SESSION_ENDED = "agent-session-ended";
export const AGENT_EDIT_ADDED = "agent-edit-added";

/** メニューの「表示」の「エージェントの編集」で、本体が前にある文書のウィンドウに送るイベント（src-tauri/src/menu.rs）。 */
export const MENU_AGENT_EDITS = "menu-agent-edits";

/** 本体とのやりとり。タブの文書ごとに作る。 */
export interface AgentEditsBackend {
  /** 今の接続中のセッションと、このタブの文書の今までの記録を受け取る。この後の記録はイベントで届く。 */
  connect(): Promise<AgentEditsSnapshot>;
}

/** 文書 `documentId` について本体とやりとりする（記録のイベントにはその文書の ID が付いて届く）。 */
export function tauriAgentEditsBackend(documentId: string): AgentEditsBackend {
  return { connect: () => invoke<AgentEditsSnapshot>(AGENT_EDITS_CONNECT, { documentId }) };
}
