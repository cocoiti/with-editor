import type { AppBackend, ConnectionInfo } from "./backend";

/** 単体テスト用の接続情報。 */
export function connectionInfo(port = 39217, token = "a".repeat(64)): ConnectionInfo {
  const url = `http://127.0.0.1:${port}/mcp`;
  return {
    port,
    token,
    url,
    command: `claude mcp add --transport http with-editor ${url} --header "Authorization: Bearer ${token}"`,
    status: { state: "listening", port },
    statusMessage: `待ち受け中（127.0.0.1:${port}）`,
    saveError: null,
  };
}

/** 本体を模したもの。`emit` で接続情報が変わったことを送る。 */
export function fakeBackend(initial = connectionInfo()) {
  let info = initial;
  const handlers = new Set<(info: ConnectionInfo) => void>();
  const emit = (next: ConnectionInfo) => {
    info = next;
    handlers.forEach((h) => h(next));
  };
  const backend: AppBackend = {
    connectionInfo: async () => info,
    changePort: async (input) => {
      const trimmed = input.trim();
      const port = /^\d+$/.test(trimmed) ? Number(trimmed) : NaN;
      if (!(port >= 1024 && port <= 65535)) {
        throw "1024〜65535 の整数を入れてください";
      }
      emit(connectionInfo(port, info.token));
      return info;
    },
    regenerateToken: async () => {
      emit(connectionInfo(info.port, "b".repeat(64)));
      return info;
    },
    onConnectionInfo: async (handler) => {
      handlers.add(handler);
      return () => handlers.delete(handler);
    },
  };
  return { backend, emit, current: () => info };
}
