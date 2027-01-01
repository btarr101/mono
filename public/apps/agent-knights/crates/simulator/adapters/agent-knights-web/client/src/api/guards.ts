import type {
  AdminGameSettings,
  AdminTtsSettings,
  AuthMe,
  CardDetails,
  CardFace,
  CreateGameStatus,
  CreatePhase,
  CreateState,
  EventVisibility,
  GameDetail,
  GameEventUpdate,
  GameListEntry,
  GameListPage,
  GameMessage,
  GameMetadata,
  GameOutcome,
  GameStateView,
  GameStatus,
  HandoffResponse,
  HistoryEvent,
  HistoryEventCategory,
  HistoryPage,
  MessagePage,
  MessageRoundTrigger,
  MessageRoundView,
  PlaybackFrameSummary,
  PlaybackPhase,
  PlaybackState,
  PlaybackStatus,
  PlaybackTrack,
  PublicGameState,
  ResumePhase,
  ResumeState,
  ResumeStatus,
  SeatAgentSettings,
  SeatLife,
  SeatMetadata,
  TableTalkModeRequest,
} from './types'

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null

const isString = (value: unknown): value is string => typeof value === 'string'

const isNumber = (value: unknown): value is number =>
  typeof value === 'number' && Number.isFinite(value)

const isNullableString = (value: unknown): value is string | null =>
  value === null || isString(value)

const isNullableNumber = (value: unknown): value is number | null =>
  value === null || isNumber(value)

const isStringArray = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every(isString)

const isNullableStringArray = (value: unknown): value is string[] | null =>
  value === null || isStringArray(value)

const isPublicGameState = (value: unknown): value is PublicGameState => {
  if (!isRecord(value)) return false
  return (
    typeof value.game_id === 'string' &&
    typeof value.status === 'string' &&
    typeof value.phase === 'string' &&
    Array.isArray(value.players) &&
    Array.isArray(value.battlefield) &&
    Array.isArray(value.stack)
  )
}

export const isGameStateView = (value: unknown): value is GameStateView => {
  if (!isRecord(value) || !isRecord(value.state)) return false
  switch (value.view) {
    case 'public':
      return isPublicGameState(value.state)
    case 'seat':
      return (
        typeof value.state.seat === 'number' &&
        isPublicGameState(value.state.public) &&
        Array.isArray(value.state.hand)
      )
    case 'full':
      return isPublicGameState(value.state.public) && Array.isArray(value.state.hidden)
    default:
      return false
  }
}

export const isGameEventUpdate = (value: unknown): value is GameEventUpdate => {
  if (!isRecord(value)) return false
  const { metadata, state, messages } = value
  return (
    isRecord(metadata) &&
    typeof metadata.game_id === 'string' &&
    isGameStateView(state) &&
    isRecord(messages) &&
    Array.isArray(messages.messages)
  )
}

const isGameStatus = (value: unknown): value is GameStatus =>
  value === 'running' || value === 'finished' || value === 'aborted'

const isGameOutcome = (value: unknown): value is GameOutcome | null => {
  if (value === null) return true
  if (!isRecord(value)) return false
  if (value.kind === 'winner') return isNumber(value.seat) && isString(value.reason)
  if (value.kind === 'draw') return isString(value.reason)
  return false
}

const isSeatMetadata = (value: unknown): value is SeatMetadata =>
  isRecord(value) &&
  isNumber(value.seat) &&
  isString(value.player_name) &&
  isString(value.deck_name) &&
  isStringArray(value.commanders)

export const isGameMetadata = (value: unknown): value is GameMetadata =>
  isRecord(value) &&
  isString(value.game_id) &&
  isGameStatus(value.status) &&
  isNumber(value.round) &&
  isNumber(value.turn) &&
  isString(value.phase) &&
  isNullableString(value.step) &&
  isNullableNumber(value.active_seat) &&
  isNullableNumber(value.priority_seat) &&
  isNullableNumber(value.pending_seat) &&
  Array.isArray(value.seats) &&
  value.seats.every(isSeatMetadata) &&
  isGameOutcome(value.outcome) &&
  isNullableString(value.error) &&
  isString(value.created_at) &&
  isString(value.updated_at)

const isSeatLife = (value: unknown): value is SeatLife =>
  isRecord(value) && isNumber(value.seat) && isNumber(value.life)

const isNullableSeatLives = (value: unknown): value is SeatLife[] | null =>
  value === null || (Array.isArray(value) && value.every(isSeatLife))

export const isGameListEntry = (value: unknown): value is GameListEntry =>
  isRecord(value) &&
  isGameMetadata(value) &&
  typeof value.live === 'boolean' &&
  isNullableSeatLives(value.seat_lives)

export const isGameDetail = (value: unknown): value is GameDetail =>
  isRecord(value) &&
  isGameMetadata(value) &&
  typeof value.live === 'boolean' &&
  isNullableSeatLives(value.seat_lives) &&
  (value.setup === null || isRecord(value.setup))

export const isGameListPage = (value: unknown): value is GameListPage =>
  isRecord(value) &&
  Array.isArray(value.games) &&
  value.games.every(isGameListEntry) &&
  Array.isArray(value.creating) &&
  value.creating.every(isCreateGameStatus) &&
  isNumber(value.total) &&
  (value.next_offset === null || isNumber(value.next_offset))

const isGameMessage = (value: unknown): value is GameMessage =>
  isRecord(value) &&
  isNumber(value.message_id) &&
  isString(value.game_id) &&
  isNumber(value.seat) &&
  isString(value.player_name) &&
  isString(value.text) &&
  isNumber(value.round) &&
  isNumber(value.turn) &&
  isNullableString(value.phase) &&
  isString(value.created_at)

const isMessageRoundTrigger = (value: unknown): value is MessageRoundTrigger =>
  value === 'manual' ||
  value === 'turn_start' ||
  value === 'round_boundary' ||
  value === 'significant_event'

const isMessageRoundView = (value: unknown): value is MessageRoundView =>
  isRecord(value) &&
  isString(value.round_id) &&
  isNumber(value.current_responder) &&
  isNullableNumber(value.last_message_id) &&
  isString(value.expires_at) &&
  isMessageRoundTrigger(value.trigger)

export const isMessagePage = (value: unknown): value is MessagePage =>
  isRecord(value) &&
  Array.isArray(value.messages) &&
  value.messages.every(isGameMessage) &&
  isNullableNumber(value.next) &&
  (value.round === null || isMessageRoundView(value.round)) &&
  typeof value.tts_enabled === 'boolean'

const isEventVisibility = (value: unknown): value is EventVisibility => {
  if (!isRecord(value)) return false
  if (value.kind === 'public' || value.kind === 'full_only') return true
  return value.kind === 'seat' && isNumber(value.seat)
}

const isHistoryEventCategory = (value: unknown): value is HistoryEventCategory =>
  value === 'spell' ||
  value === 'ability' ||
  value === 'land' ||
  value === 'combat' ||
  value === 'damage' ||
  value === 'life' ||
  value === 'permanent' ||
  value === 'card' ||
  value === 'counter' ||
  value === 'target' ||
  value === 'resource' ||
  value === 'phase' ||
  value === 'engine' ||
  value === 'other'

const isHistoryEvent = (value: unknown): value is HistoryEvent => {
  if (!isRecord(value)) return false
  if (!isNumber(value.seq) || !isString(value.occurred_at)) return false
  if (!isEventVisibility(value.visibility) || !isRecord(value.payload)) return false
  const payload = value.payload
  if (payload.type === 'thought_recorded') {
    return (
      isNumber(payload.thought_id) &&
      isNumber(payload.seat) &&
      isString(payload.text) &&
      isString(payload.created_at)
    )
  }
  if (payload.type === 'game') {
    return (
      isNumber(payload.round) &&
      isNumber(payload.turn) &&
      (payload.phase === null || isString(payload.phase)) &&
      isString(payload.kind) &&
      isHistoryEventCategory(payload.category) &&
      isNullableNumber(payload.actor) &&
      isNullableString(payload.object) &&
      isNullableString(payload.source) &&
      isString(payload.summary)
    )
  }
  return false
}

export const isHistoryPage = (value: unknown): value is HistoryPage =>
  isRecord(value) &&
  Array.isArray(value.events) &&
  value.events.every(isHistoryEvent) &&
  isNumber(value.total) &&
  (value.next_offset === null || isNumber(value.next_offset))

const isCreateState = (value: unknown): value is CreateState =>
  value === 'creating' || value === 'ready' || value === 'failed'

const isCreatePhase = (value: unknown): value is CreatePhase =>
  value === 'resolving_decks' ||
  value === 'loading_cards' ||
  value === 'validating_decks' ||
  value === 'starting_engine' ||
  value === 'ready' ||
  value === 'failed'

export const isCreateGameStatus = (value: unknown): value is CreateGameStatus =>
  isRecord(value) &&
  isString(value.game_id) &&
  isCreateState(value.state) &&
  isCreatePhase(value.phase) &&
  isNumber(value.progress_percent) &&
  isNullableString(value.message) &&
  isString(value.updated_at) &&
  (value.metadata === null || isGameMetadata(value.metadata)) &&
  isNullableStringArray(value.seat_tokens) &&
  isNullableStringArray(value.seat_handles)

const isResumeState = (value: unknown): value is ResumeState =>
  value === 'resuming' || value === 'ready' || value === 'failed'

const isResumePhase = (value: unknown): value is ResumePhase =>
  value === 'preparing_setup' ||
  value === 'loading_action_log' ||
  value === 'replaying' ||
  value === 'ready' ||
  value === 'failed'

export const isResumeStatus = (value: unknown): value is ResumeStatus =>
  isRecord(value) &&
  isString(value.game_id) &&
  isResumeState(value.state) &&
  isResumePhase(value.phase) &&
  isNumber(value.replayed_actions) &&
  isNumber(value.total_actions) &&
  isNumber(value.progress_percent) &&
  isNullableString(value.message) &&
  isString(value.updated_at) &&
  (value.metadata === null || isGameMetadata(value.metadata)) &&
  isNullableStringArray(value.seat_tokens) &&
  isNullableString(value.spectator_token) &&
  isNullableString(value.admin_token)

const isPlaybackState = (value: unknown): value is PlaybackState =>
  value === 'building' || value === 'ready' || value === 'failed'

const isPlaybackPhase = (value: unknown): value is PlaybackPhase =>
  value === 'loading_action_log' ||
  value === 'preparing_setup' ||
  value === 'replaying' ||
  value === 'ready' ||
  value === 'failed'

const isPlaybackFrameSummary = (value: unknown): value is PlaybackFrameSummary =>
  isRecord(value) &&
  isNumber(value.index) &&
  isString(value.at) &&
  isString(value.label) &&
  isNumber(value.round) &&
  isNumber(value.turn) &&
  isString(value.phase) &&
  isNullableNumber(value.active_seat)

const isPlaybackTrack = (value: unknown): value is PlaybackTrack =>
  isRecord(value) &&
  isString(value.game_id) &&
  isNumber(value.total_actions) &&
  isNumber(value.duration_ms) &&
  Array.isArray(value.frames) &&
  value.frames.every(isPlaybackFrameSummary) &&
  Array.isArray(value.messages) &&
  value.messages.every(isGameMessage)

export const isPlaybackStatus = (value: unknown): value is PlaybackStatus =>
  isRecord(value) &&
  isString(value.game_id) &&
  isPlaybackState(value.state) &&
  isPlaybackPhase(value.phase) &&
  isNumber(value.replayed_actions) &&
  isNumber(value.total_actions) &&
  isNumber(value.progress_percent) &&
  isNullableString(value.message) &&
  isString(value.updated_at) &&
  (value.track === null || isPlaybackTrack(value.track))

export const isHandoffResponse = (value: unknown): value is HandoffResponse =>
  isRecord(value) && isString(value.game_id) && isStringArray(value.seat_tokens)

export const isAuthMe = (value: unknown): value is AuthMe =>
  isRecord(value) && typeof value.admin === 'boolean' && isNullableString(value.username)

export const isOkResponse = (value: unknown): value is { ok: boolean } =>
  isRecord(value) && typeof value.ok === 'boolean'

const isTableTalkMode = (value: unknown): value is TableTalkModeRequest['table_talk'] =>
  value === 'off' ||
  value === 'turn_start' ||
  value === 'round_boundary' ||
  value === 'significant_event'

const isAdminTtsSettings = (value: unknown): value is AdminTtsSettings =>
  isRecord(value) &&
  typeof value.enabled === 'boolean' &&
  typeof value.available === 'boolean' &&
  isNumber(value.speed) &&
  isString(value.instructions) &&
  isNumber(value.default_speed) &&
  isString(value.default_instructions)

const isSeatAgentSettings = (value: unknown): value is SeatAgentSettings =>
  isRecord(value) &&
  (value.kind === 'external' || value.kind === 'integrated') &&
  (value.startup_prompt === undefined || isNullableString(value.startup_prompt))

export const isAdminGameSettings = (value: unknown): value is AdminGameSettings =>
  isRecord(value) &&
  isTableTalkMode(value.table_talk) &&
  isNumber(value.message_timeout_ms) &&
  isNumber(value.action_timeout_ms) &&
  isAdminTtsSettings(value.tts) &&
  typeof value.agents_available === 'boolean' &&
  Array.isArray(value.seat_agents) &&
  value.seat_agents.every(isSeatAgentSettings)

export const isClearMessageRoundResponse = (
  value: unknown,
): value is { ok: boolean; cleared_round_id: string | null } =>
  isRecord(value) && typeof value.ok === 'boolean' && isNullableString(value.cleared_round_id)

const isCardFace = (value: unknown): value is CardFace =>
  isRecord(value) &&
  isString(value.name) &&
  isNullableString(value.mana_cost) &&
  isNullableString(value.type_line) &&
  isNullableString(value.oracle_text) &&
  isNullableString(value.image_uri_small) &&
  isNullableString(value.image_uri_normal)

export const isCardDetails = (value: unknown): value is CardDetails =>
  isRecord(value) &&
  isString(value.name) &&
  isNullableString(value.oracle_id) &&
  isNullableString(value.mana_cost) &&
  isString(value.type_line) &&
  isNullableString(value.oracle_text) &&
  isStringArray(value.color_identity) &&
  isNullableString(value.power) &&
  isNullableString(value.toughness) &&
  isNullableString(value.image_uri_small) &&
  isNullableString(value.image_uri_normal) &&
  Array.isArray(value.card_faces) &&
  value.card_faces.every(isCardFace)
