import { Card, Container, SimpleGrid, Stack, Text, Title } from '@mantine/core'

type Game = {
  name: string
  description: string
  href: string
}

const games: Game[] = [
  {
    name: 'Grappl',
    description: 'Small grappling-hook platformer.',
    href: '/grappl/',
  },
]

export const App = () => (
  <Container size="lg" py="xl">
    <Stack gap="lg">
      <Title order={1}>Games</Title>
      <SimpleGrid cols={{ base: 1, sm: 2, md: 3 }}>
        {games.map(game => (
          <Card component="a" href={game.href} key={game.name} padding="lg" radius="md" shadow="sm" withBorder>
            <Text fw={700} size="xl">
              {game.name}
            </Text>
            <Text c="dimmed">{game.description}</Text>
          </Card>
        ))}
      </SimpleGrid>
    </Stack>
  </Container>
)
