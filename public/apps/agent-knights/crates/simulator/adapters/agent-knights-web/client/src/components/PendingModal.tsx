import type {
  AttackTargetView,
  GameActionChoices,
  PendingGameAction,
  PublicPlayerState,
  TargetView,
} from '../api/types'
import { ActionTimer } from './ActionTimer'
import { GameSheet } from './GameSheet'
import { ProseText } from './ProseText'

interface PendingModalProps {
  action: PendingGameAction
  players: PublicPlayerState[]
  objectNames: Map<number, string>
  onClose: () => void
}

const playerName = (players: PublicPlayerState[], seat: number, fallback?: string) =>
  players.find(player => player.seat === seat)?.player_name ?? fallback ?? `seat ${seat}`

const targetLabel = (
  target: TargetView,
  players: PublicPlayerState[],
  objectNames: Map<number, string>,
) =>
  target.kind === 'player'
    ? playerName(players, target.seat, target.name)
    : (objectNames.get(target.object_id) ?? target.name)

const attackTargetLabel = (
  target: AttackTargetView,
  players: PublicPlayerState[],
  objectNames: Map<number, string>,
) => {
  if (target.kind === 'player') return playerName(players, target.seat, target.name)
  return objectNames.get(target.object_id) ?? target.name
}

const objectName = (objectNames: Map<number, string>, objectId: number, fallback?: string) =>
  objectNames.get(objectId) ?? fallback ?? `object ${objectId}`

const ChoicesView = ({
  choices,
  players,
  objectNames,
}: {
  choices: GameActionChoices
  players: PublicPlayerState[]
  objectNames: Map<number, string>
}) => {
  switch (choices.kind) {
    case 'priority':
      return (
        <div className="pending-section">
          <h4>Priority actions</h4>
          <ul>
            {choices.actions.map(action => (
              <li key={action.index}>
                <code>{action.index}</code> · {action.kind} — {action.label}
              </li>
            ))}
          </ul>
        </div>
      )
    case 'boolean':
      return (
        <div className="pending-section">
          <h4>Boolean</h4>
          <p>
            <ProseText players={players} text={choices.description} />
          </p>
          <p>
            Can accept: {choices.can_accept ? 'yes' : 'no'}
            {choices.source_name ? ` · Source: ${choices.source_name}` : ''}
          </p>
        </div>
      )
    case 'number':
      return (
        <div className="pending-section">
          <h4>Number</h4>
          <p>
            <ProseText players={players} text={choices.description} />
          </p>
          <p>
            Range: {choices.min}–{choices.max}
            {choices.is_x_value ? ' · X value' : ''}
          </p>
        </div>
      )
    case 'text':
      return (
        <div className="pending-section">
          <h4>Text</h4>
          <p>
            <ProseText players={players} text={choices.description} />
          </p>
          {choices.placeholder && <p>Placeholder: {choices.placeholder}</p>}
          {choices.initial_value && <p>Initial: {choices.initial_value}</p>}
          {choices.allowed_names && choices.allowed_names.length > 0 && (
            <p>Allowed: {choices.allowed_names.join(', ')}</p>
          )}
        </div>
      )
    case 'objects':
      return (
        <div className="pending-section">
          <h4>Objects</h4>
          <p>
            <ProseText players={players} text={choices.description} />
          </p>
          <p>
            Choose {choices.min}
            {choices.max !== null ? `–${choices.max}` : '+'}
            {choices.allow_partial_completion ? ' (partial completion allowed)' : ''}
          </p>
          <ul>
            {choices.candidates.map(candidate => (
              <li key={candidate.object_id}>
                {candidate.name}
                {candidate.legal ? '' : ' (illegal)'}
              </li>
            ))}
          </ul>
        </div>
      )
    case 'options':
      return (
        <div className="pending-section">
          <h4>Options</h4>
          <p>
            <ProseText players={players} text={choices.description} />
          </p>
          <p>
            Choose {choices.min}–{choices.max}
          </p>
          <ul>
            {choices.options.map(option => (
              <li key={option.index}>
                <code>{option.index}</code> {option.description}
                {option.legal ? '' : ' (illegal)'}
                {option.point_cost !== null ? ` · cost ${option.point_cost}` : ''}
                {option.repeatable ? ' · repeatable' : ''}
                {option.max_count !== null ? ` · max ${option.max_count}` : ''}
              </li>
            ))}
          </ul>
        </div>
      )
    case 'order':
      return (
        <div className="pending-section">
          <h4>Order</h4>
          <p>
            <ProseText players={players} text={choices.description} />
          </p>
          <p>{choices.private ? 'Private ordering' : 'Public ordering'}</p>
          <ul>
            {choices.items.map(item => (
              <li key={item.object_id}>{item.name}</li>
            ))}
          </ul>
        </div>
      )
    case 'attackers':
      return (
        <div className="pending-section">
          <h4>Attackers</h4>
          {choices.options.length === 0 && <p>No attackers offered.</p>}
          <ul>
            {choices.options.map(option => (
              <li key={option.creature}>
                {objectName(objectNames, option.creature)} →{' '}
                {option.valid_targets.length === 0
                  ? 'no legal targets'
                  : option.valid_targets
                      .map(target => attackTargetLabel(target, players, objectNames))
                      .join(', ')}
                {option.must_attack ? ' · must attack' : ''}
              </li>
            ))}
          </ul>
        </div>
      )
    case 'blockers':
      return (
        <div className="pending-section">
          <h4>Blockers</h4>
          {choices.options.length === 0 && <p>No blocks offered.</p>}
          <ul>
            {choices.options.map(option => (
              <li key={option.attacker}>
                Attacker {objectName(objectNames, option.attacker)}: block with{' '}
                {option.valid_blockers.length === 0
                  ? 'none'
                  : option.valid_blockers
                      .map(blocker => objectName(objectNames, blocker))
                      .join(', ')}
                {option.min_blockers > 0 ? ` · min ${option.min_blockers}` : ''}
              </li>
            ))}
          </ul>
        </div>
      )
    case 'distribution':
      return (
        <div className="pending-section">
          <h4>Distribution</h4>
          <p>
            <ProseText players={players} text={choices.description} />
          </p>
          <p>
            Total {choices.total} · minimum {choices.min_per_target} per target
          </p>
          <ul>
            {choices.targets.map(target => (
              <li key={`${target.target.kind}-${target.name}`}>{target.name}</li>
            ))}
          </ul>
        </div>
      )
    case 'colors':
      return (
        <div className="pending-section">
          <h4>Colors</h4>
          <p>
            <ProseText players={players} text={choices.description} />
          </p>
          <p>
            Choose {choices.count}
            {choices.same_color ? ' · same color' : ''}
            {choices.distinct_colors ? ' · distinct colors' : ''}
          </p>
          <p>Available: {choices.available_colors.join(', ')}</p>
        </div>
      )
    case 'counters':
      return (
        <div className="pending-section">
          <h4>Counters</h4>
          <p>
            Target: {choices.target_name} · total {choices.min_total}–{choices.max_total}
          </p>
          <ul>
            {choices.available.map(counter => (
              <li key={counter.index}>
                <code>{counter.index}</code> {counter.name} — {counter.description} (available{' '}
                {counter.available})
              </li>
            ))}
          </ul>
        </div>
      )
    case 'partition':
      return (
        <div className="pending-section">
          <h4>Partition</h4>
          <p>
            <ProseText players={players} text={choices.description} />
          </p>
          <p>
            {choices.primary_label} / {choices.secondary_label}
          </p>
          <ul>
            {choices.cards.map(card => (
              <li key={card.object_id}>{card.name}</li>
            ))}
          </ul>
        </div>
      )
    case 'proliferate':
      return (
        <div className="pending-section">
          <h4>Proliferate</h4>
          {choices.permanents.length > 0 && (
            <p>Permanents: {choices.permanents.map(item => item.name).join(', ')}</p>
          )}
          {choices.players.length > 0 && (
            <p>Players: {choices.players.map(item => item.name).join(', ')}</p>
          )}
        </div>
      )
    case 'targets':
      return (
        <div className="pending-section">
          <h4>Targets</h4>
          <p>{choices.context}</p>
          {choices.requirements.map((requirement, index) => (
            <div key={`${requirement.description}-${index}`}>
              <p>
                {requirement.description} · {requirement.min_targets}–{requirement.max_targets}{' '}
                targets
                {requirement.additional_target_budget !== null
                  ? ` · extra budget ${requirement.additional_target_budget}`
                  : ''}
              </p>
              <ul>
                {requirement.legal_targets.map((target, targetIndex) => (
                  <li key={`${requirement.description}-${targetIndex}`}>
                    {targetLabel(target, players, objectNames)}
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      )
    case 'mana_payment':
      return (
        <div className="pending-section">
          <h4>Mana payment</h4>
          <p>
            {choices.subject} · payable: {choices.payable ? 'yes' : 'no'}
            {choices.life_to_pay > 0 ? ` · pay ${choices.life_to_pay} life` : ''}
          </p>
          {choices.mana_ability_steps.length > 0 && (
            <ul>
              {choices.mana_ability_steps.map((step, index) => (
                <li key={`${step.source}-${step.ability_index}-${index}`}>
                  {step.source_name ?? objectName(objectNames, step.source)} · ability{' '}
                  {step.ability_index}
                </li>
              ))}
            </ul>
          )}
          {choices.warnings.length > 0 && <p>Warnings: {choices.warnings.join('; ')}</p>}
        </div>
      )
    default: {
      const exhaustive: never = choices
      return <div className="pending-section">{String(exhaustive)}</div>
    }
  }
}

export const PendingModal = ({ action, players, objectNames, onClose }: PendingModalProps) => {
  const seatName = playerName(players, action.seat)
  return (
    <GameSheet opened title="Pending decision" onClose={onClose}>
      <div className="pending-section">
        <h4>Decision</h4>
        <p>
          <span className={`pn pn-${action.seat % 4}`}>{seatName}</span>
          {action.significant ? ' · significant' : ' · mechanical'}
        </p>
        {action.prompt && (
          <p>
            <ProseText players={players} text={action.prompt} />
          </p>
        )}
        {action.expires_at && (
          <div className="pending-decision-timer">
            <ActionTimer expiresAt={action.expires_at} />
          </div>
        )}
      </div>
      <ChoicesView choices={action.choices} objectNames={objectNames} players={players} />
      <div className="pending-section">
        <h4>Next step</h4>
        <p>{action.next_step}</p>
      </div>
      <div className="pending-section">
        <details>
          <summary>Submission template</summary>
          <pre className="pending-template">
            {JSON.stringify(action.submission_template, null, 2)}
          </pre>
        </details>
      </div>
      <p className="sheet-sub" style={{ marginTop: 10 }}>
        Read-only omniscient spectator view.
      </p>
    </GameSheet>
  )
}
