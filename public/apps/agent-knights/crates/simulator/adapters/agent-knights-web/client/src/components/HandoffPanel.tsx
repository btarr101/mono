import type { SeatMetadata } from '../api/types'
import { CopyButton } from './CopyButton'

interface HandoffPanelProps {
  gameId: string
  seatTokens: string[]
  seats: SeatMetadata[]
  watchUrl?: string
  showPrompts?: boolean
}

const seatAgentPrompt = (
  gameId: string,
  seat: SeatMetadata | undefined,
  seatIndex: number,
  token: string,
) => {
  const who = seat ? `${seat.player_name} (${seat.deck_name})` : `Seat ${seatIndex}`
  const origin = typeof window === 'undefined' ? '' : window.location.origin
  const watchUrl = `${origin}/games/${gameId}`
  const mcpUrl = `${origin}/mcp`
  return `You are seat ${seatIndex} — ${who} — in Agent Knights game ${gameId}.

Connect to the agent-knights MCP server over Streamable HTTP at ${mcpUrl} and use this seat token (secret):
${token}

Pass it as \`seat_token\` on seat tool calls (or \`token\` on viewer tools). Play the seat with the MCP tools:
- get_game_updates / get_game_actions: read pending decisions and updates
- submit_game_action: submit your choice (include a short thought on significant decisions)
- record_thought: journal your private reasoning
- send_game_message / pass_game_message_priority: table talk when a message round is open

The public table is watchable at ${watchUrl}.`
}

export const HandoffPanel = ({
  gameId,
  seatTokens,
  seats,
  watchUrl,
  showPrompts = false,
}: HandoffPanelProps) => (
  <div className="handoff">
    {watchUrl && (
      <div className="handoff-link">
        <span>{watchUrl}</span>
        <CopyButton value={watchUrl} />
      </div>
    )}
    <div className="handoff-warning">
      <b>Seat tokens are secrets.</b> Anyone with a seat token can play that seat. The watch link is
      public — share it freely.
    </div>
    {seatTokens.map((token, index) => {
      const seat = seats[index]
      return (
        <div className="token-row" key={`${token.slice(0, 8)}-${index}`}>
          <b>
            Seat {index}
            {seat ? ` · ${seat.player_name}` : ''}
          </b>
          <span className="token-value" title={token}>
            {token}
          </span>
          <CopyButton value={token} />
        </div>
      )
    })}
    <details open={showPrompts}>
      <summary>Agent prompt snippets</summary>
      {seatTokens.map((token, index) => {
        const seat = seats[index]
        const prompt = seatAgentPrompt(gameId, seat, index, token)
        return (
          <div className="prompt-row" key={`prompt-${index}`}>
            <div className="prompt-label">
              Seat {index}
              {seat ? ` · ${seat.player_name}` : ''}
              <CopyButton label="Copy prompt" value={prompt} />
            </div>
            <pre className="prompt-block">{prompt}</pre>
          </div>
        )
      })}
    </details>
  </div>
)
