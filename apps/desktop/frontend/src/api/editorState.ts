import type { AgentState } from "../app/types";

interface Update {
  revision: number;
  full: boolean;
  state: Partial<AgentState>;
  removed: string[];
}

export function createStateReader(request: (since: number | null) => Promise<Update>) {
  let revision: number | null = null;
  let previous: AgentState | undefined;
  let queue = Promise.resolve();
  async function read(): Promise<AgentState> {
    const update = await request(revision);
    if (update.full || !previous) {
      previous = update.state as AgentState;
    } else if (revision !== update.revision) {
      const next = { ...previous, ...update.state };
      if (update.state.snapshot) {
        const snapshot: Record<string, unknown> = { ...previous.snapshot, ...update.state.snapshot };
        for (const key of update.removed) delete snapshot[key];
        next.snapshot = snapshot;
      }
      previous = next;
    }
    revision = update.revision;
    return previous;
  }
  return () => {
    const response = queue.then(read);
    queue = response.then(
      () => {},
      () => {},
    );
    return response;
  };
}
