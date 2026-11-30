import type { ConnectedAgent } from "./store";
import { t } from "../i18n";

/** 接続中のエージェントがいないときの文言（docs/spec/agent-edits.md の「接続中のエージェント」）。 */
export const NO_AGENTS_MESSAGE = t("agentEdits.noAgents");

/** 下端の欄に入れる、接続中のエージェントの一覧。入りきらないときは右端で切って `…` を出す（CSS の text-overflow）。 */
export interface AgentPresence {
  readonly element: HTMLElement;
  /** 接続中のエージェント（始まった順）を出し直す。 */
  render(agents: readonly ConnectedAgent[]): void;
}

export function createAgentPresence(): AgentPresence {
  const element = document.createElement("div");
  element.className = "agent-presence";
  const render = (agents: readonly ConnectedAgent[]) => {
    if (agents.length === 0) {
      element.textContent = NO_AGENTS_MESSAGE;
      return;
    }
    element.replaceChildren(
      ...agents.map((agent) => {
        const item = document.createElement("span");
        item.className = "agent-presence-item";
        item.dataset.sessionId = agent.sessionId;
        const mark = document.createElement("span");
        mark.className = "agent-presence-mark";
        mark.textContent = "●";
        mark.style.color = agent.color;
        const name = document.createElement("span");
        name.className = "agent-presence-name";
        name.textContent = agent.name;
        item.append(mark, name);
        return item;
      }),
    );
  };
  render([]);
  return { element, render };
}
