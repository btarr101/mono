export type GameStatus = 'running' | 'finished' | 'aborted'

export type GameOutcome =
  | { kind: 'winner'; seat: number; reason: string }
  | { kind: 'draw'; reason: string }

export interface SeatMetadata {
  seat: number
  player_name: string
  deck_name: string
  commanders: string[]
}

export interface GameMetadata {
  game_id: string
  status: GameStatus
  round: number
  turn: number
  phase: string
  step: string | null
  active_seat: number | null
  priority_seat: number | null
  pending_seat: number | null
  seats: SeatMetadata[]
  outcome: GameOutcome | null
  error: string | null
  created_at: string
  updated_at: string
}

export interface SeatLife {
  seat: number
  life: number
}

export interface GameSetupSummary {
  table_talk: string | null
  tts: NarrationSettings | null
  message_timeout_ms: number | null
  action_timeout_ms: number | null
  silent_seats: number[]
  deck_sources: (string | null)[]
  deck_names: string[] | null
  player_names: string[] | null
  base_seed: number | null
  max_turns: number | null
  priority_prompt_policy: string | null
  simulator_revision: string | null
  seat_agents: SeatAgentSettings[]
}

export interface GameDetail extends GameMetadata {
  live: boolean
  seat_lives: SeatLife[] | null
  setup: GameSetupSummary | null
}

export interface GameListEntry extends GameMetadata {
  live: boolean
  seat_lives: SeatLife[] | null
}

export interface GameListPage {
  games: GameListEntry[]
  creating: CreateGameStatus[]
  total: number
  next_offset: number | null
}

export type ZoneKind =
  | 'battlefield'
  | 'stack'
  | 'graveyard'
  | 'exile'
  | 'command'
  | 'hand'
  | 'library'

export type AttachmentTargetView =
  | { kind: 'object'; object_id: number }
  | { kind: 'player'; seat: number }

export interface GameObjectView {
  object_id: number
  name: string
  zone: ZoneKind
  owner: number
  controller: number
  tapped: boolean
  face_down: boolean
  is_commander: boolean
  mana_cost: string | null
  type_line: string
  power: number | null
  toughness: number | null
  counters: Record<string, number>
  attached_to: AttachmentTargetView | null
  attachments: number[]
  buffs: string[]
  command_tax: number
}

export type TargetView =
  | { kind: 'player'; seat: number; name: string }
  | { kind: 'object'; object_id: number; name: string }

export type AttackTargetView =
  | { kind: 'player'; seat: number; name: string }
  | { kind: 'planeswalker'; object_id: number; name: string }
  | { kind: 'battle'; object_id: number; name: string }

export interface StackObjectView {
  object_id: number
  name: string
  ability_text: string | null
  controller: number
  is_ability: boolean
  targets: TargetView[]
}

export interface CommanderDamageView {
  from_seat: number
  damage: number
}

export interface PublicPlayerState {
  seat: number
  player_name: string
  eliminated: boolean
  life: number
  hand_size: number
  library_size: number
  graveyard: GameObjectView[]
  exile: GameObjectView[]
  command_zone: GameObjectView[]
  poison_counters: number
  commander_damage: CommanderDamageView[]
}

export interface AttackerView {
  creature: number
  target: AttackTargetView
}

export interface BlockerView {
  blocker: number
  attacker: number
}

export interface CombatView {
  attacking_seat: number | null
  attackers: AttackerView[]
  blockers: BlockerView[]
}

export interface PublicGameState {
  game_id: string
  status: GameStatus
  round: number
  turn: number
  phase: string
  step: string | null
  active_seat: number | null
  priority_seat: number | null
  players: PublicPlayerState[]
  battlefield: GameObjectView[]
  stack: StackObjectView[]
  combat: CombatView | null
}

export interface PriorityActionView {
  index: number
  kind: string
  label: string
}

export interface SelectableObjectView {
  object_id: number
  name: string
  legal: boolean
}

export interface ObjectOptionView {
  object_id: number
  name: string
}

export interface OptionView {
  index: number
  description: string
  legal: boolean
  point_cost: number | null
  repeatable: boolean
  max_count: number | null
}

export interface AttackerOptionView {
  creature: number
  valid_targets: AttackTargetView[]
  must_attack: boolean
}

export interface BlockerOptionView {
  attacker: number
  valid_blockers: number[]
  min_blockers: number
}

export interface DistributeTargetView {
  target: TargetView
  name: string
}

export interface CounterOptionView {
  index: number
  name: string
  description: string
  available: number
}

export interface PlayerOptionView {
  seat: number
  name: string
}

export interface TargetRequirementView {
  description: string
  min_targets: number
  max_targets: number
  legal_targets: TargetView[]
  legal_target_sets: TargetView[][]
  additional_target_budget: number | null
}

export interface ManaActivationView {
  source: number
  source_name: string | null
  ability_index: number
}

export type GameActionChoices =
  | { kind: 'priority'; actions: PriorityActionView[] }
  | {
      kind: 'boolean'
      description: string
      can_accept: boolean
      source: string | null
      source_name: string | null
    }
  | {
      kind: 'number'
      description: string
      min: number
      max: number
      is_x_value: boolean
      source: string | null
    }
  | {
      kind: 'text'
      description: string
      placeholder: string | null
      initial_value: string | null
      require_known_value: boolean
      allowed_names: string[] | null
      source: string | null
    }
  | {
      kind: 'objects'
      description: string
      source: string | null
      candidates: SelectableObjectView[]
      min: number
      max: number | null
      allow_partial_completion: boolean
    }
  | {
      kind: 'options'
      description: string
      source: string | null
      options: OptionView[]
      min: number
      max: number
    }
  | {
      kind: 'order'
      description: string
      source: string | null
      items: ObjectOptionView[]
      private: boolean
    }
  | { kind: 'attackers'; options: AttackerOptionView[] }
  | { kind: 'blockers'; options: BlockerOptionView[] }
  | {
      kind: 'distribution'
      description: string
      source: string | null
      total: number
      min_per_target: number
      targets: DistributeTargetView[]
    }
  | {
      kind: 'colors'
      description: string
      source: string | null
      count: number
      same_color: boolean
      distinct_colors: boolean
      available_colors: string[]
    }
  | {
      kind: 'counters'
      target: TargetView
      target_name: string
      min_total: number
      max_total: number
      available: CounterOptionView[]
      source: string | null
    }
  | {
      kind: 'partition'
      description: string
      source: string | null
      cards: ObjectOptionView[]
      primary_label: string
      secondary_label: string
    }
  | {
      kind: 'proliferate'
      permanents: ObjectOptionView[]
      players: PlayerOptionView[]
    }
  | {
      kind: 'targets'
      context: string
      source: string | null
      requirements: TargetRequirementView[]
    }
  | {
      kind: 'mana_payment'
      subject: string
      source: string | null
      payable: boolean
      plan_id: number
      request_hash: number
      life_to_pay: number
      mana_ability_steps: ManaActivationView[]
      warnings: string[]
    }

export interface PendingGameAction {
  action_id: string
  seat: number
  prompt: string | null
  significant: boolean
  expires_at?: string | null
  submission_template: unknown
  next_step: string
  choices: GameActionChoices
}

export interface SeatGameState {
  seat: number
  public: PublicGameState
  hand: GameObjectView[]
  pending_game_action: PendingGameAction | null
}

export interface FullPlayerHiddenState {
  seat: number
  hand: GameObjectView[]
  library: GameObjectView[]
}

export interface FullGameState {
  public: PublicGameState
  hidden: FullPlayerHiddenState[]
  pending_game_action: PendingGameAction | null
  seed: number | null
}

export type GameStateView =
  | { view: 'public'; state: PublicGameState }
  | { view: 'seat'; state: SeatGameState }
  | { view: 'full'; state: FullGameState }

export interface GameMessage {
  message_id: number
  game_id: string
  seat: number
  player_name: string
  text: string
  round: number
  turn: number
  phase: string | null
  created_at: string
}

export type MessageRoundTrigger = 'manual' | 'turn_start' | 'round_boundary' | 'significant_event'

export interface MessageRoundView {
  round_id: string
  current_responder: number
  last_message_id: number | null
  expires_at: string
  trigger: MessageRoundTrigger
}

export interface MessagePage {
  messages: GameMessage[]
  next: number | null
  round: MessageRoundView | null
  tts_enabled: boolean
}

export type HistoryEventCategory =
  | 'spell'
  | 'ability'
  | 'land'
  | 'combat'
  | 'damage'
  | 'life'
  | 'permanent'
  | 'card'
  | 'counter'
  | 'target'
  | 'resource'
  | 'phase'
  | 'engine'
  | 'other'

export type EventVisibility =
  | { kind: 'public' }
  | { kind: 'seat'; seat: number }
  | { kind: 'full_only' }

export type HistoryPayload =
  | {
      type: 'game'
      round: number
      turn: number
      phase: string | null
      kind: string
      category: HistoryEventCategory
      actor: number | null
      object: string | null
      source: string | null
      summary: string
      amount?: number | null
      life?: number | null
    }
  | {
      type: 'thought_recorded'
      thought_id: number
      seat: number
      text: string
      created_at: string
    }

export interface HistoryEvent {
  seq: number
  occurred_at: string
  visibility: EventVisibility
  payload: HistoryPayload
}

export interface HistoryPage {
  events: HistoryEvent[]
  total: number
  next_offset: number | null
}

export interface ThoughtRecord {
  thought_id: number
  seat: number
  text: string
  created_at: string
  seq: number
}

export type ResumeState = 'resuming' | 'ready' | 'failed'
export type ResumePhase =
  | 'preparing_setup'
  | 'loading_action_log'
  | 'replaying'
  | 'ready'
  | 'failed'

export interface ResumeStatus {
  game_id: string
  state: ResumeState
  phase: ResumePhase
  replayed_actions: number
  total_actions: number
  progress_percent: number
  message: string | null
  updated_at: string
  metadata: GameMetadata | null
  seat_tokens: string[] | null
  spectator_token: string | null
  admin_token: string | null
}

export type PlaybackState = 'building' | 'ready' | 'failed'
export type PlaybackPhase =
  | 'loading_action_log'
  | 'preparing_setup'
  | 'replaying'
  | 'ready'
  | 'failed'

export interface PlaybackFrameSummary {
  index: number
  at: string
  label: string
  round: number
  turn: number
  phase: string
  active_seat: number | null
}

export interface PlaybackTrack {
  game_id: string
  total_actions: number
  duration_ms: number
  frames: PlaybackFrameSummary[]
  messages: GameMessage[]
}

export interface PlaybackStatus {
  game_id: string
  state: PlaybackState
  phase: PlaybackPhase
  replayed_actions: number
  total_actions: number
  progress_percent: number
  message: string | null
  updated_at: string
  track: PlaybackTrack | null
}

export type CreateState = 'creating' | 'ready' | 'failed'
export type CreatePhase =
  | 'resolving_decks'
  | 'loading_cards'
  | 'validating_decks'
  | 'starting_engine'
  | 'ready'
  | 'failed'

export interface CreateGameStatus {
  game_id: string
  state: CreateState
  phase: CreatePhase
  progress_percent: number
  message: string | null
  updated_at: string
  metadata: GameMetadata | null
  seat_tokens: string[] | null
  seat_handles: string[] | null
}

export interface HandoffResponse {
  game_id: string
  seat_tokens: string[]
}

export interface AuthMe {
  admin: boolean
  username: string | null
}

export interface TableTalkModeRequest {
  table_talk: 'off' | 'turn_start' | 'round_boundary' | 'significant_event'
}

export type NarrationSettings =
  | { state: 'disabled' }
  | { state: 'enabled'; speed: number | null; instructions: string | null }

export type NarrationSettingsRequest =
  | { state: 'disabled' }
  | { state: 'enabled'; speed?: number; instructions?: string }

export type SeatAgentKind = 'external' | 'integrated'

export interface SeatAgentSettings {
  kind: SeatAgentKind
  startup_prompt?: string | null
}

export interface AdminTtsSettings {
  enabled: boolean
  available: boolean
  speed: number
  instructions: string
  default_speed: number
  default_instructions: string
}

export interface AdminGameSettings {
  table_talk: TableTalkModeRequest['table_talk']
  message_timeout_ms: number
  action_timeout_ms: number
  tts: AdminTtsSettings
  agents_available: boolean
  seat_agents: SeatAgentSettings[]
}

export interface UpdateGameSettingsRequest {
  table_talk?: TableTalkModeRequest['table_talk']
  message_timeout_ms?: number
  action_timeout_ms?: number
  tts?: NarrationSettingsRequest
  seat_agents?: SeatAgentSettings[]
}

export interface CreateGameRequest {
  decks: string[]
  deck_names?: string[]
  player_names?: string[]
  base_seed?: number
  max_turns?: number
  message_timeout_ms?: number
  action_timeout_ms?: number
  greetings?: string[]
  silent_seats?: number[]
  table_talk?: TableTalkModeRequest['table_talk']
  tts?: NarrationSettingsRequest
  seat_agents?: SeatAgentSettings[]
}

export interface CardFace {
  name: string
  mana_cost: string | null
  type_line: string | null
  oracle_text: string | null
  image_uri_small: string | null
  image_uri_normal: string | null
}

export interface CardDetails {
  name: string
  oracle_id: string | null
  mana_cost: string | null
  type_line: string
  oracle_text: string | null
  color_identity: string[]
  power: string | null
  toughness: string | null
  image_uri_small: string | null
  image_uri_normal: string | null
  card_faces: CardFace[]
}

export interface GameEventUpdate {
  metadata: GameMetadata
  state: GameStateView
  messages: MessagePage
}
