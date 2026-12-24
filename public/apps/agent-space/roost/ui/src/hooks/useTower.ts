import { useEffect, useState } from "react";

import {
    createAgent as createAgentRequest,
    fetchState,
    notify,
    removeAgent,
    startAgent,
    stopAgent,
    type CreateAgentInput,
    type NotifyInput,
    type TowerState,
} from "../api";

const emptyState: TowerState = { agents: [] };

export type Status = { text: string; ok: boolean };

function errorMessage(error: unknown): string {
    return error instanceof Error ? error.message : String(error);
}

export const useTower = () => {
    const [tower, setTower] = useState<TowerState>(emptyState);
    const [status, setStatus] = useState<Status | null>(null);
    const [sending, setSending] = useState(false);
    const [creating, setCreating] = useState(false);
    const [busyAgent, setBusyAgent] = useState<string | null>(null);

    async function refresh() {
        try {
            setTower(await fetchState());
        } catch (error) {
            setStatus({ text: errorMessage(error), ok: false });
        }
    }

    useEffect(() => {
        void refresh();
        const events = new EventSource("/api/events");
        events.onmessage = () => void refresh();
        const timer = window.setInterval(() => void refresh(), 5000);
        return () => {
            events.close();
            window.clearInterval(timer);
        };
    }, []);

    async function send(input: NotifyInput): Promise<boolean> {
        setSending(true);
        setStatus(null);
        try {
            await notify(input);
            setStatus({ text: "Sent.", ok: true });
            await refresh();
            return true;
        } catch (error) {
            setStatus({ text: errorMessage(error), ok: false });
            return false;
        } finally {
            setSending(false);
        }
    }

    async function createAgent(input: CreateAgentInput): Promise<boolean> {
        setCreating(true);
        setStatus(null);
        try {
            const agent = await createAgentRequest(input);
            setStatus({ text: `Created ${agent.role ?? agent.id}.`, ok: true });
            await refresh();
            return true;
        } catch (error) {
            setStatus({ text: errorMessage(error), ok: false });
            return false;
        } finally {
            setCreating(false);
        }
    }

    async function runAgentAction(
        id: string,
        action: "start" | "stop" | "remove",
    ) {
        setBusyAgent(id);
        try {
            if (action === "start") {
                await startAgent(id);
            } else if (action === "stop") {
                await stopAgent(id);
            } else {
                await removeAgent(id);
            }
            await refresh();
        } catch (error) {
            setStatus({ text: errorMessage(error), ok: false });
        } finally {
            setBusyAgent(null);
        }
    }

    return {
        tower,
        status,
        sending,
        creating,
        busyAgent,
        send,
        createAgent,
        runAgentAction,
    };
};
