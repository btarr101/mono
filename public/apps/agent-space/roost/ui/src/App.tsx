import { Container, Stack, Title } from "@mantine/core";
import { useState } from "react";

import { AgentsTable } from "./components/AgentsTable";
import { CreateAgentForm } from "./components/CreateAgentForm";
import { NotifyForm } from "./components/NotifyForm";
import { useTower } from "./hooks/useTower";

export const App = () => {
    const {
        tower,
        status,
        sending,
        creating,
        busyAgent,
        send,
        createAgent,
        runAgentAction,
    } = useTower();
    const [to, setTo] = useState("");
    const targets = Array.from(
        new Set(
            tower.agents.flatMap((agent) =>
                agent.role ? [agent.role, agent.id] : [agent.id],
            ),
        ),
    );

    return (
        <Container fluid py="xl">
            <Stack gap="lg">
                <Title order={2}>Roost</Title>
                <CreateAgentForm
                    creating={creating}
                    status={status}
                    onCreate={createAgent}
                />
                <AgentsTable
                    agents={tower.agents}
                    busyAgent={busyAgent}
                    onAction={(id, action) => void runAgentAction(id, action)}
                    onSelect={setTo}
                />
                <NotifyForm
                    sending={sending}
                    status={status}
                    targets={targets}
                    to={to}
                    onToChange={setTo}
                    onSend={send}
                />
            </Stack>
        </Container>
    );
};
