import { useInfiniteQuery, useMutation } from '@tanstack/react-query'
import { Link, useNavigate } from 'react-router'

import { fetchGames, startResume } from '../api/games'
import type { GameListEntry } from '../api/types'
import { seatAvatar } from '../brand'
import { ProseText } from '../components/ProseText'
import { formatDateTime, statusLabel, turnLabel } from '../game/game-format'
import { useAuthMe } from '../hooks/useAuth'

const pageSize = 20

const GameRow = ({
  game,
  onResume,
  resumePending,
  isAdmin,
}: {
  game: GameListEntry
  onResume: (gameId: string) => void
  resumePending: boolean
  isAdmin: boolean
}) => {
  const players = game.seats.map(seat => ({
    seat: seat.seat,
    player_name: seat.player_name,
  }))
  const lifeBySeat = new Map((game.seat_lives ?? []).map(entry => [entry.seat, entry.life]))
  const activeName =
    game.active_seat === null
      ? null
      : (players.find(player => player.seat === game.active_seat)?.player_name ??
        `seat ${game.active_seat}`)
  const isLive = game.live && game.status === 'running'
  const resumable = !game.live && game.status === 'running'
  const gameOutcome = game.outcome
  const outcome =
    gameOutcome?.kind === 'winner'
      ? `Winner: ${players.find(player => player.seat === gameOutcome.seat)?.player_name ?? `seat ${gameOutcome.seat}`}`
      : gameOutcome?.kind === 'draw'
        ? 'Draw'
        : null

  return (
    <article className="game-row">
      <div className="game-top">
        {isLive ? (
          <span className="live-pill">
            <i />
            Live
          </span>
        ) : resumable ? (
          <span className="muted-pill">Resumable</span>
        ) : (
          <span className="muted-pill">{statusLabel(game.status)}</span>
        )}
        <span className="game-title">{turnLabel(game)}</span>
        <span className="game-meta">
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
        </span>
      </div>
      <div className="seat-line">
        {game.seats.map(seat => {
          const life = lifeBySeat.get(seat.seat)
          return (
            <span className="seat-inline" key={seat.seat} title={seat.deck_name}>
              <img alt="" src={seatAvatar(seat.seat)} />
              <b className={`pn pn-${seat.seat % 4}`}>{seat.player_name}</b>
              <span>
                {seat.deck_name}
                {life !== undefined ? ` · ${life}` : ''}
              </span>
            </span>
          )
        })}
      </div>
      {game.status === 'aborted' && game.error && (
        <div className="game-meta" style={{ marginLeft: 0 }}>
          {game.error}
        </div>
      )}
      <div className="game-actions">
        {resumable && isAdmin ? (
          <button
            className="btn primary"
            disabled={resumePending}
            type="button"
            onClick={() => onResume(game.game_id)}
          >
            {resumePending ? 'Resuming…' : 'Resume'}
          </button>
        ) : (
          <Link className={`btn ${isLive ? 'primary' : ''}`} to={`/games/${game.game_id}`}>
            {isLive ? 'Watch table' : 'Open table'}
          </Link>
        )}
      </div>
    </article>
  )
}

export const HomePage = () => {
  const navigate = useNavigate()
  const authQuery = useAuthMe()
  const isAdmin = authQuery.data?.admin ?? false

  const gamesQuery = useInfiniteQuery({
    queryKey: ['games'],
    queryFn: ({ pageParam }) => fetchGames(pageParam, pageSize),
    initialPageParam: 0,
    getNextPageParam: lastPage => lastPage.next_offset ?? undefined,
  })

  const resumeMutation = useMutation({
    mutationFn: (gameId: string) => startResume(gameId),
    onSuccess: status => {
      navigate(`/games/${status.game_id}`)
    },
  })

  const games = gamesQuery.data?.pages.flatMap(page => page.games) ?? []
  const liveGames = games.filter(game => game.live && game.status === 'running')
  const resumableGames = games.filter(game => !game.live && game.status === 'running')
  const finishedGames = games.filter(game => game.status !== 'running')
  const loading = gamesQuery.isLoading

  return (
    <div className="page-wrap">
      <div className="page-head" style={{ display: 'flex', alignItems: 'flex-start', gap: 12 }}>
        <div style={{ flex: 1 }}>
          <h1>Live tables</h1>
          <p>Watch public Commander games with full omniscience. No account needed.</p>
        </div>
        {isAdmin && (
          <Link className="btn primary" to="/create">
            Create game
          </Link>
        )}
      </div>

      {loading && <p className="muted-empty">Loading tables…</p>}
      {gamesQuery.isError && <p className="auth-error">Could not load games.</p>}

      {!loading && !gamesQuery.isError && games.length === 0 && (
        <div className="home-empty" style={{ marginTop: 24 }}>
          No games yet. Games are created by the admin from the browser or by the host CLI / MCP
          server. {isAdmin ? <Link to="/create">Create the first game</Link> : null}
        </div>
      )}

      {liveGames.length > 0 && (
        <>
          <h2 className="section">Live</h2>
          {liveGames.map(game => (
            <GameRow
              game={game}
              isAdmin={isAdmin}
              key={game.game_id}
              resumePending={resumeMutation.isPending}
              onResume={gameId => resumeMutation.mutate(gameId)}
            />
          ))}
        </>
      )}

      {resumableGames.length > 0 && (
        <>
          <h2 className="section">Resumable</h2>
          {resumableGames.map(game => (
            <GameRow
              game={game}
              isAdmin={isAdmin}
              key={game.game_id}
              resumePending={resumeMutation.isPending}
              onResume={gameId => resumeMutation.mutate(gameId)}
            />
          ))}
        </>
      )}

      {finishedGames.length > 0 && (
        <>
          <h2 className="section">Finished</h2>
          {finishedGames.map(game => (
            <GameRow
              game={game}
              isAdmin={isAdmin}
              key={game.game_id}
              resumePending={resumeMutation.isPending}
              onResume={gameId => resumeMutation.mutate(gameId)}
            />
          ))}
        </>
      )}

      {gamesQuery.hasNextPage && (
        <div className="load-more-row">
          <button
            className="btn"
            disabled={gamesQuery.isFetchingNextPage}
            type="button"
            onClick={() => void gamesQuery.fetchNextPage()}
          >
            {gamesQuery.isFetchingNextPage ? 'Loading…' : 'Load more'}
          </button>
        </div>
      )}

      <p className="home-note">
        <b>Admin</b> signs in with a username/password account to create games, resume persisted
        games, end a game, or clear a message round. Spectators never need an account.{' '}
        {!isAdmin && <Link to="/admin/login">Admin sign in</Link>}
      </p>
    </div>
  )
}
