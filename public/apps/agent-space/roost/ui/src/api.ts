export type AgentRuntime =
    | { state: "unbound" | "starting" | "idle" | "stopped" }
    | { state: "dispatching"; batch_id: number }
    | { state: "busy"; batch_id: number | null; turn_id: string | null }
    | { state: "error"; message: string };

export type ManagedAgentStatus = {
    id: string;
    display_name: string;
    role: string | null;
    profile: string | null;
    model: string | null;
    workspace: string;
    thread_id: string | null;
    runtime: AgentRuntime;
    queue_depth: number;
};

export type TowerState = {
    agents: ManagedAgentStatus[];
};

export type NotifyInput = {
    from?: string;
    to: string;
    subject?: string;
    body: string;
};

export type CreateAgentInput = {
    id: string;
    role?: string;
    display_name?: string;
    workspace?: string;
    instructions?: string;
    autostart?: boolean;
};

export async function fetchState(): Promise<TowerState> {
    const response = await fetch("/api/state");
    if (!response.ok) {
        throw new Error(await response.text());
    }
    return response.json();
}

export async function notify(input: NotifyInput): Promise<void> {
    const response = await fetch("/api/notify", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(input),
    });
    if (!response.ok) {
        throw new Error(await response.text());
    }
}

export async function createAgent(
    input: CreateAgentInput,
): Promise<ManagedAgentStatus> {
    const response = await fetch("/api/agents", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(input),
    });
    if (!response.ok) {
        throw new Error(await response.text());
    }
    return response.json();
}

export async function startAgent(id: string): Promise<void> {
    const response = await fetch(
        `/api/agents/${encodeURIComponent(id)}/start`,
        { method: "POST" },
    );
    if (!response.ok) {
        throw new Error(await response.text());
    }
}

export async function stopAgent(id: string): Promise<void> {
    const response = await fetch(`/api/agents/${encodeURIComponent(id)}/stop`, {
        method: "POST",
    });
    if (!response.ok) {
        throw new Error(await response.text());
    }
}

export async function removeAgent(id: string): Promise<void> {
    const response = await fetch(`/api/agents/${encodeURIComponent(id)}`, {
        method: "DELETE",
    });
    if (!response.ok) {
        throw new Error(await response.text());
    }
}
