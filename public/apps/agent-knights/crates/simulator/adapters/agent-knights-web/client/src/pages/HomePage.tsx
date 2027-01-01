import {
  Alert,
  Anchor,
  Avatar,
  Badge,
  Box,
  Button,
  Center,
  Container,
  Group,
  Paper,
  Progress,
  Stack,
  Text,
  Title,
} from '@mantine/core'
import { useInfiniteQuery, useMutation } from '@tanstack/react-query'
import { Link, useNavigate } from 'react-router'

import { apiErrorMessage } from '../api/client'
import { fetchGames, startResume } from '../api/games'
import type { CreateGameStatus, GameListEntry } from '../api/types'
import { seatAvatar, seatTone } from '../brand'
import { ProseText } from '../components/ProseText'
import {
  createPhaseLabel,
  formatDateTime,
  playerDisplayName,
  statusLabel,
  turnLabel,
} from '../game/game-format'
import { useAuthStatus } from '../hooks/useAuth'

const pageSize = 20

const CreatingGameRow = ({ game }: { game: CreateGameStatus }) => (
  <Paper withBorder component="article" p="sm" radius="md">
    <Stack gap="xs">
      <Group gap="xs" justify="space-between" wrap="wrap">
        <Group gap="xs" wrap="nowrap">
          <Badge color="accent" size="sm" tt="uppercase" variant="dot">
            Creating
          </Badge>
          <Text fw={600} size="sm">
            {createPhaseLabel(game.phase)}
          </Text>
        </Group>
        <Text c="dimmed" size="xs" style={{ fontVariantNumeric: 'tabular-nums' }}>
          {game.progress_percent}%
        </Text>
      </Group>
      <Progress
        aria-label="Creation progress"
        color="accent"
        size="sm"
        transitionDuration={300}
        value={game.progress_percent}
      />
    </Stack>
  </Paper>
)

const GameRow = ({
  game,
  onResume,
  resumePending,
  resumeError,
  isAdmin,
}: {
  game: GameListEntry
  onResume: (gameId: string) => void
  resumePending: boolean
  resumeError: string | null
  isAdmin: boolean
}) => {
  const players = game.seats.map(seat => ({
    seat: seat.seat,
    player_name: seat.player_name,
  }))
  const lifeBySeat = new Map((game.seat_lives ?? []).map(entry => [entry.seat, entry.life]))
  const activeName = game.active_seat === null ? null : playerDisplayName(players, game.active_seat)
  const isLive = game.live && game.status === 'running'
  const resumable = !game.live && game.status === 'running'
  const gameOutcome = game.outcome
  const outcome =
    gameOutcome?.kind === 'winner'
      ? `Winner: ${playerDisplayName(players, gameOutcome.seat)}`
      : gameOutcome?.kind === 'draw'
        ? 'Draw'
        : null

  return (
    <Paper withBorder component="article" p="sm" radius="md">
      <Stack gap="xs">
        <Group gap="xs" justify="space-between" wrap="wrap">
          <Group gap="xs" wrap="nowrap">
            {isLive ? (
              <Badge color="live" size="sm" tt="uppercase" variant="dot">
                Live
              </Badge>
            ) : (
              <Badge
                c="var(--mantine-color-dark-4)"
                color="gray"
                size="sm"
                tt="uppercase"
                variant="transparent"
              >
                {resumable ? 'Resumable' : statusLabel(game.status)}
              </Badge>
            )}
            <Text fw={600} size="sm">
              {turnLabel(game)}
            </Text>
          </Group>
          <Text c="dimmed" size="xs">
            {activeName ? (
              <>
                <ProseText players={players} text={activeName} />
                &apos;s turn
              </>
            ) : outcome ? (
              outcome
            ) : (
              `Updated ${formatDateTime(game.updated_at)}`
            )}
          </Text>
        </Group>
        <Group gap="md" wrap="wrap">
          {game.seats.map(seat => {
            const life = lifeBySeat.get(seat.seat)
            return (
              <Group gap={6} key={seat.seat} title={seat.deck_name} wrap="nowrap">
                <Avatar alt="" size={28} src={seatAvatar(seat.seat)} />
                <Text className={`pn pn-${seatTone(seat.seat)}`} fw={600} size="xs">
                  {seat.player_name}
                </Text>
                <Text c="dimmed" size="xs" style={{ fontVariantNumeric: 'tabular-nums' }}>
                  {seat.deck_name}
                  {life !== undefined ? ` · ${life}` : ''}
                </Text>
              </Group>
            )
          })}
        </Group>
        {game.status === 'aborted' && game.error && (
          <Text c="dimmed" size="xs">
            {game.error}
          </Text>
        )}
        {resumeError && (
          <Alert color="danger" p="xs" variant="light">
            {resumeError}
          </Alert>
        )}
        <Group gap="xs">
          {resumable && isAdmin ? (
            <Button
              disabled={resumePending}
              size="compact-sm"
              variant="filled"
              onClick={() => onResume(game.game_id)}
            >
              {resumePending ? 'Resuming…' : 'Resume'}
            </Button>
          ) : (
            <>
              <Button
                component={Link}
                size="compact-sm"
                to={`/games/${game.game_id}`}
                variant={isLive ? 'filled' : 'default'}
              >
                {isLive ? 'Watch table' : 'Open table'}
              </Button>
              <Button
                component={Link}
                size="compact-sm"
                to={`/games/${game.game_id}?playback=1`}
                variant="default"
              >
                Playback
              </Button>
            </>
          )}
        </Group>
      </Stack>
    </Paper>
  )
}

const SectionTitle = ({ children }: { children: string }) => (
  <Text c="dimmed" component="h2" fw={600} fz="xs" lts="0.03em" mb="xs" mt="xl" tt="uppercase">
    {children}
  </Text>
)

export const HomePage = () => {
  const navigate = useNavigate()
  const auth = useAuthStatus()
  const isAdmin = auth.state === 'admin'

  const gamesQuery = useInfiniteQuery({
    queryKey: ['games'],
    queryFn: ({ pageParam }) => fetchGames(pageParam, pageSize),
    initialPageParam: 0,
    getNextPageParam: lastPage => lastPage.next_offset ?? undefined,
    refetchInterval: result =>
      (result.state.data?.pages[0]?.creating.length ?? 0) > 0 ? 500 : false,
  })

  const resumeMutation = useMutation({
    mutationFn: (gameId: string) => startResume(gameId),
    onSuccess: status => {
      navigate(`/games/${status.game_id}`)
    },
  })

  const creatingGames = gamesQuery.data?.pages[0]?.creating ?? []
  // Creation persists the game record just before the job flips to ready, so a
  // game can briefly appear in both lists; prefer the creating row until done.
  const creatingIds = new Set(creatingGames.map(game => game.game_id))
  const games = (gamesQuery.data?.pages.flatMap(page => page.games) ?? []).filter(
    game => !creatingIds.has(game.game_id),
  )
  const liveGames = games.filter(game => game.live && game.status === 'running')
  const resumableGames = games.filter(game => !game.live && game.status === 'running')
  const finishedGames = games.filter(game => game.status !== 'running')
  const loading = gamesQuery.isLoading

  const resumeStateFor = (gameId: string) => ({
    pending: resumeMutation.isPending && resumeMutation.variables === gameId,
    error:
      resumeMutation.isError && resumeMutation.variables === gameId
        ? apiErrorMessage(resumeMutation.error)
        : null,
  })

  return (
    <Container pb={64} pt={24} px={16} size={860}>
      <Group align="flex-start" gap="sm" justify="space-between" mb="lg">
        <Box>
          <Title mb={4} order={1} size="h3">
            Live tables
          </Title>
          <Text c="dimmed" size="sm">
            Watch public Commander games with full omniscience. No account needed.
          </Text>
        </Box>
        {isAdmin && (
          <Button component={Link} size="compact-sm" to="/create" variant="filled">
            Create game
          </Button>
        )}
      </Group>

      {loading && (
        <Text c="dimmed" size="sm">
          Loading tables…
        </Text>
      )}
      {gamesQuery.isError && (
        <Alert color="danger" p="sm" variant="light">
          <Group gap="sm" justify="space-between" wrap="wrap">
            <Text size="sm">{apiErrorMessage(gamesQuery.error)}</Text>
            <Button
              disabled={gamesQuery.isFetching}
              size="compact-xs"
              variant="default"
              onClick={() => void gamesQuery.refetch()}
            >
              {gamesQuery.isFetching ? 'Retrying…' : 'Retry'}
            </Button>
          </Group>
        </Alert>
      )}

      {!loading && !gamesQuery.isError && games.length === 0 && creatingGames.length === 0 && (
        <Paper withBorder maw="60ch" mt="xl" p="lg" radius="md">
          <Text c="dimmed" size="sm">
            No games yet. Games are created by the admin from the browser or by the host CLI / MCP
            server.{' '}
            {isAdmin ? (
              <Anchor component={Link} size="sm" to="/create">
                Create the first game
              </Anchor>
            ) : null}
          </Text>
        </Paper>
      )}

      {creatingGames.length > 0 && (
        <Stack gap="sm">
          <SectionTitle>Creating</SectionTitle>
          {creatingGames.map(game => (
            <CreatingGameRow game={game} key={game.game_id} />
          ))}
        </Stack>
      )}

      {liveGames.length > 0 && (
        <Stack gap="sm">
          <SectionTitle>Live</SectionTitle>
          {liveGames.map(game => (
            <GameRow
              game={game}
              isAdmin={isAdmin}
              key={game.game_id}
              resumeError={resumeStateFor(game.game_id).error}
              resumePending={resumeStateFor(game.game_id).pending}
              onResume={gameId => resumeMutation.mutate(gameId)}
            />
          ))}
        </Stack>
      )}

      {resumableGames.length > 0 && (
        <Stack gap="sm">
          <SectionTitle>Resumable</SectionTitle>
          {resumableGames.map(game => (
            <GameRow
              game={game}
              isAdmin={isAdmin}
              key={game.game_id}
              resumeError={resumeStateFor(game.game_id).error}
              resumePending={resumeStateFor(game.game_id).pending}
              onResume={gameId => resumeMutation.mutate(gameId)}
            />
          ))}
        </Stack>
      )}

      {finishedGames.length > 0 && (
        <Stack gap="sm">
          <SectionTitle>Finished</SectionTitle>
          {finishedGames.map(game => (
            <GameRow
              game={game}
              isAdmin={isAdmin}
              key={game.game_id}
              resumeError={resumeStateFor(game.game_id).error}
              resumePending={resumeStateFor(game.game_id).pending}
              onResume={gameId => resumeMutation.mutate(gameId)}
            />
          ))}
        </Stack>
      )}

      {gamesQuery.hasNextPage && (
        <Center py="md">
          <Button
            disabled={gamesQuery.isFetchingNextPage}
            size="compact-sm"
            variant="default"
            onClick={() => void gamesQuery.fetchNextPage()}
          >
            {gamesQuery.isFetchingNextPage ? 'Loading…' : 'Load more'}
          </Button>
        </Center>
      )}

      <Text c="dimmed" maw="70ch" mt="xl" size="xs">
        <Text c="var(--mantine-color-dark-0)" component="b" fw={700}>
          Admin
        </Text>{' '}
        signs in with a username/password account to create games, resume persisted games, end a
        game, or clear a message round. Spectators never need an account.{' '}
        {!isAdmin && (
          <Anchor component={Link} size="xs" to="/admin/login">
            Admin sign in
          </Anchor>
        )}
      </Text>
    </Container>
  )
}
