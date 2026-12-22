import { Container, Stack, Title } from "@mantine/core";

import { MailLogTable } from "./components/MailLogTable";
import { RolesTable } from "./components/RolesTable";
import { SendMailForm } from "./components/SendMailForm";
import { useTower } from "./hooks/useTower";

export const App = () => {
    const { tower, status, sending, send } = useTower();

    return (
        <Container size="lg" py="xl">
            <Stack gap="lg">
                <Title order={2}>Control Tower</Title>

                <RolesTable agents={tower.agents} />
                <SendMailForm sending={sending} status={status} onSend={send} />
                <MailLogTable messages={tower.messages} />
            </Stack>
        </Container>
    );
};
